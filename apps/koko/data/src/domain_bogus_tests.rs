//! Bogus-arg tests for the settings domain arms (accounts,
//! ACP, integrations, computer, machines): a missing or
//! non-string text arg read as "" and wiped add-account /
//! search / join drafts, reset chosen picks and filters,
//! cleared confirm targets, or sent real calls naming no
//! account, token, machine, or path — a bogus switch read
//! as off and sent `enabled: false`, and a bogus project
//! list read as `[]` and wiped account assignments. Every
//! bogus arm must act on nothing and send nothing; explicit
//! empty text still clears drafts and searches for real.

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

/// Args that name no text: missing, a number, a bool.
fn bogus_text() -> Vec<Vec<Value>> {
    vec![vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]]
}

/// Args that name no row: the bogus texts plus explicit "".
fn bogus_id() -> Vec<Vec<Value>> {
    let mut all = bogus_text();
    all.push(vec![Value::str("")]);
    all
}

#[test]
fn account_select_bogus_keeps_selection_and_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.selected_account = "claude-code:default".to_string();
    for args in bogus_id() {
        settings(&mut koko, &mut store, "accountSelect", &args);
        assert_eq!(
            koko.settings_page.selected_account, "claude-code:default",
            "{args:?}"
        );
    }
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "accountSelect",
        &[Value::str("codex:@agent")],
    );
    assert_eq!(koko.settings_page.selected_account, "codex:@agent");
}

#[test]
fn add_account_drafts_bogus_keep_values() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.add_account.kind = "codex".to_string();
    koko.settings_page.add_account.name = "work".to_string();
    koko.settings_page.add_account.folder = "/home/x".to_string();
    koko.settings_page.add_account.mode = "paste".to_string();
    for args in bogus_id() {
        settings(&mut koko, &mut store, "accountAddProvider", &args);
        assert_eq!(koko.settings_page.add_account.kind, "codex", "{args:?}");
        settings(&mut koko, &mut store, "accountAddMode", &args);
        assert_eq!(koko.settings_page.add_account.mode, "paste", "{args:?}");
    }
    // An unknown mode word is no mode either.
    settings(
        &mut koko,
        &mut store,
        "accountAddMode",
        &[Value::str("carrier-pigeon")],
    );
    assert_eq!(koko.settings_page.add_account.mode, "paste");
    for args in bogus_text() {
        settings(&mut koko, &mut store, "accountAddName", &args);
        assert_eq!(koko.settings_page.add_account.name, "work", "{args:?}");
        settings(&mut koko, &mut store, "accountAddFolder", &args);
        assert_eq!(koko.settings_page.add_account.folder, "/home/x", "{args:?}");
    }
    // Explicit values still apply, including the clear.
    settings(
        &mut koko,
        &mut store,
        "accountAddProvider",
        &[Value::str("cursor")],
    );
    assert_eq!(koko.settings_page.add_account.kind, "cursor");
    settings(
        &mut koko,
        &mut store,
        "accountAddMode",
        &[Value::str("device_code")],
    );
    assert_eq!(koko.settings_page.add_account.mode, "device_code");
    settings(&mut koko, &mut store, "accountAddName", &[Value::str("")]);
    assert_eq!(koko.settings_page.add_account.name, "");
}

#[test]
fn account_login_input_and_finish_bogus_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.add_account.login_id = "login-1".to_string();
    koko.settings_page.add_account.paste_code = "123456".to_string();
    for args in bogus_text() {
        settings(&mut koko, &mut store, "accountLoginInput", &args);
        assert_eq!(
            koko.settings_page.add_account.paste_code, "123456",
            "{args:?}"
        );
    }
    // A bogus make-default flag must not finish the login
    // with make_default read as off.
    for args in [vec![], vec![Value::Number(1.0)], vec![Value::str("true")]] {
        settings(&mut koko, &mut store, "accountLoginFinish", &args);
    }
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "accountLoginInput",
        &[Value::str("654321")],
    );
    assert_eq!(koko.settings_page.add_account.paste_code, "654321");
    assert_eq!(staged_texts(&store).len(), 1);
    settings(
        &mut koko,
        &mut store,
        "accountLoginFinish",
        &[Value::Bool(true)],
    );
    assert_eq!(staged_texts(&store).len(), 2);
}

#[test]
fn account_rename_and_color_bogus_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // A missing/non-string name read as "" and renamed the
    // account to nothing; same for the color.
    for args in [
        vec![Value::str("claude-code:default")],
        vec![Value::str("claude-code:default"), Value::Number(1.0)],
        vec![Value::str("claude-code:default"), Value::Bool(true)],
        vec![Value::str(""), Value::str("new name")],
        vec![Value::str("claude-code:"), Value::str("new name")],
        vec![Value::str(":default"), Value::str("new name")],
    ] {
        settings(&mut koko, &mut store, "accountRename", &args);
        settings(&mut koko, &mut store, "accountColor", &args);
    }
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "accountRename",
        &[Value::str("claude-code:default"), Value::str("new name")],
    );
    settings(
        &mut koko,
        &mut store,
        "accountColor",
        &[Value::str("claude-code:default"), Value::str("#f00")],
    );
    assert_eq!(staged_texts(&store).len(), 2);
}

#[test]
fn account_suggest_bogus_switch_persists_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
    koko.settings_page.accounts = vec![
        serde_json::from_value(json!({
            "provider": {"kind": "claude-code", "instance": "default"},
            "name": "Claude",
            "identity": {"email": "grope@example.com", "plan": "Max"},
            "status": "signed_in",
        }))
        .expect("account summary"),
    ];
    // A bogus switch read as off and persisted manual_only.
    for args in [
        vec![Value::str("claude-code:default")],
        vec![Value::str("claude-code:default"), Value::str("yes")],
        vec![Value::str("claude-code:default"), Value::Number(f64::NAN)],
    ] {
        settings(&mut koko, &mut store, "accountSuggest", &args);
        let doc = koko.settings_page.doc();
        assert!(
            !doc.extra.contains_key("accounts_shared"),
            "{args:?} persisted a suggestion choice"
        );
    }
    settings(
        &mut koko,
        &mut store,
        "accountSuggest",
        &[Value::str("claude-code:default"), Value::Bool(false)],
    );
    assert!(
        koko.settings_page
            .doc()
            .extra
            .contains_key("accounts_shared")
    );
}

#[test]
fn account_projects_save_bogus_paths_keep_assignments() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        serde_json::from_value(json!({
            "providers": {"claude-code": {
                "project_accounts": {"/repo/a": "default", "/repo/b": "other"}
            }}
        }))
        .expect("settings doc"),
    ));
    koko.settings_page.projects_account = "claude-code:default".to_string();
    // A bogus or unparseable path list read as [] and wiped
    // every assignment for the account.
    for args in [
        vec![Value::str("claude-code:default")],
        vec![Value::str("claude-code:default"), Value::Number(1.0)],
        vec![Value::str("claude-code:default"), Value::str("not json")],
        vec![Value::str("claude-code:default"), Value::str("{}")],
        vec![Value::str("claude-code:default"), Value::str("[1]")],
        vec![Value::str(""), Value::str("[]")],
    ] {
        settings(&mut koko, &mut store, "accountProjectsSave", &args);
        let doc = koko.settings_page.doc();
        let assigned = &doc.providers["claude-code"].project_accounts;
        assert_eq!(assigned.len(), 2, "{args:?} wiped assignments");
        assert_eq!(
            koko.settings_page.projects_account, "claude-code:default",
            "{args:?} closed the chooser"
        );
    }
    // A real list still saves, and a real [] still clears.
    settings(
        &mut koko,
        &mut store,
        "accountProjectsSave",
        &[
            Value::str("claude-code:default"),
            Value::str("[\"/repo/c\"]"),
        ],
    );
    let doc = koko.settings_page.doc();
    let assigned = &doc.providers["claude-code"].project_accounts;
    assert_eq!(assigned.get("/repo/c").map(String::as_str), Some("default"));
    assert_eq!(assigned.get("/repo/b").map(String::as_str), Some("other"));
    assert_eq!(koko.settings_page.projects_account, "");
}

#[test]
fn confirm_targets_bogus_keep_pending_choice() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.sign_out_account = "claude-code:default".to_string();
    koko.settings_page.remove_account = "codex:default".to_string();
    koko.settings_page.projects_account = "cursor:default".to_string();
    koko.settings_page.acp_install_confirm = "agent-1".to_string();
    koko.settings_page.acp_remove_confirm = "agent-2".to_string();
    for args in bogus_id() {
        settings(&mut koko, &mut store, "accountSignOut", &args);
        settings(&mut koko, &mut store, "accountRemove", &args);
        settings(&mut koko, &mut store, "accountProjectsOpen", &args);
        settings(&mut koko, &mut store, "acpInstall", &args);
        settings(&mut koko, &mut store, "acpRemoveOpen", &args);
        assert_eq!(
            koko.settings_page.sign_out_account, "claude-code:default",
            "{args:?}"
        );
        assert_eq!(
            koko.settings_page.remove_account, "codex:default",
            "{args:?}"
        );
        assert_eq!(
            koko.settings_page.projects_account, "cursor:default",
            "{args:?}"
        );
        assert_eq!(
            koko.settings_page.acp_install_confirm, "agent-1",
            "{args:?}"
        );
        assert_eq!(koko.settings_page.acp_remove_confirm, "agent-2", "{args:?}");
    }
    settings(
        &mut koko,
        &mut store,
        "accountSignOut",
        &[Value::str("cursor:default")],
    );
    assert_eq!(koko.settings_page.sign_out_account, "cursor:default");
}

#[test]
fn empty_confirm_arms_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // No confirm target chosen: the confirm arms sent
    // install/remove calls naming "".
    for source in ["acpInstallConfirm", "acpRemove", "machineRemoveConfirm"] {
        settings(&mut koko, &mut store, source, &[]);
    }
    assert!(staged_texts(&store).is_empty());
    koko.settings_page.acp_install_confirm = "agent-1".to_string();
    settings(&mut koko, &mut store, "acpInstallConfirm", &[]);
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn account_sign_in_and_create_bogus_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for args in bogus_id() {
        settings(&mut koko, &mut store, "accountSignIn", &args);
        assert!(!koko.settings_page.add_account.open, "{args:?}");
        settings(&mut koko, &mut store, "accountCreate", &args);
    }
    settings(
        &mut koko,
        &mut store,
        "accountCreate",
        &[Value::str("claude-code"), Value::Number(1.0)],
    );
    settings(
        &mut koko,
        &mut store,
        "accountCreate",
        &[Value::str("claude-code"), Value::str("")],
    );
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "accountSignIn",
        &[Value::str("codex")],
    );
    assert!(koko.settings_page.add_account.open);
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn acp_search_form_and_panel_bogus_keep_drafts() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.acp_search = "git".to_string();
    koko.settings_page.acp_panel = "agent-1:command".to_string();
    koko.settings_page
        .acp_form
        .insert("program".to_string(), "my-agent".to_string());
    koko.settings_page
        .acp_form
        .insert("key_value".to_string(), "secret".to_string());
    for args in bogus_text() {
        settings(&mut koko, &mut store, "acpSearch", &args);
        assert_eq!(koko.settings_page.acp_search, "git", "{args:?}");
    }
    for args in [
        vec![],
        vec![Value::str("program")],
        vec![Value::str("program"), Value::Number(1.0)],
        vec![Value::str(""), Value::str("x")],
        vec![Value::str("bogus-field"), Value::str("x")],
    ] {
        settings(&mut koko, &mut store, "acpForm", &args);
        assert_eq!(
            koko.settings_page
                .acp_form
                .get("program")
                .map(String::as_str),
            Some("my-agent"),
            "{args:?}"
        );
        assert!(!koko.settings_page.acp_form.contains_key(""), "{args:?}");
        assert!(
            !koko.settings_page.acp_form.contains_key("bogus-field"),
            "{args:?}"
        );
    }
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::Number(1.0), Value::str("keys")],
        vec![Value::str("agent-1"), Value::Number(1.0)],
    ] {
        settings(&mut koko, &mut store, "acpPanel", &args);
        assert_eq!(koko.settings_page.acp_panel, "agent-1:command", "{args:?}");
    }
    settings(&mut koko, &mut store, "acpSearch", &[Value::str("")]);
    assert_eq!(koko.settings_page.acp_search, "");
    settings(
        &mut koko,
        &mut store,
        "acpForm",
        &[Value::str("program"), Value::str("other")],
    );
    assert_eq!(
        koko.settings_page
            .acp_form
            .get("program")
            .map(String::as_str),
        Some("other")
    );
    settings(
        &mut koko,
        &mut store,
        "acpPanel",
        &[Value::str("agent-1"), Value::str("keys")],
    );
    assert_eq!(koko.settings_page.acp_panel, "agent-1:keys");
}

#[test]
fn acp_calls_bogus_id_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for source in ["acpUpdate", "acpUpgrade", "acpSetSecret", "acpSignIn"] {
        for args in bogus_id() {
            settings(&mut koko, &mut store, source, &args);
        }
    }
    for args in [
        vec![],
        vec![Value::str("agent-1")],
        vec![Value::str(""), Value::str("prog")],
        vec![Value::str("agent-1"), Value::Number(1.0)],
    ] {
        settings(&mut koko, &mut store, "acpOwn", &args);
    }
    for args in [
        vec![],
        vec![Value::str(""), Value::str("prog"), Value::str("")],
        vec![Value::str("name"), Value::str(""), Value::str("")],
        vec![Value::str("name"), Value::str("prog"), Value::Number(1.0)],
    ] {
        settings(&mut koko, &mut store, "acpAddLocal", &args);
    }
    assert!(staged_texts(&store).is_empty());
    settings(&mut koko, &mut store, "acpSignIn", &[Value::str("agent-1")]);
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn integrations_picks_and_filters_bogus_keep_choices() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.integrations_agent = "codex".to_string();
    koko.settings_page.integrations_project = "p1".to_string();
    koko.settings_page.integrations_kind = "connectors".to_string();
    koko.settings_page.integrations_search = "git".to_string();
    koko.settings_page.skills_filter = "enabled".to_string();
    koko.settings_page.skills_search = "lint".to_string();
    koko.settings_page.plugins_filter = "disabled".to_string();
    koko.settings_page.plugins_search = "fmt".to_string();
    koko.settings_page.projects_selected = "p2".to_string();
    koko.settings_page.worktrees_loaded = true;
    for args in bogus_id() {
        settings(&mut koko, &mut store, "integrationsAgent", &args);
        settings(&mut koko, &mut store, "integrationsProject", &args);
        settings(&mut koko, &mut store, "integrationsKind", &args);
        settings(&mut koko, &mut store, "skillsFilter", &args);
        settings(&mut koko, &mut store, "pluginsFilter", &args);
        settings(&mut koko, &mut store, "projectsSelect", &args);
    }
    for bogus in ["bogus", "Codex", "all"] {
        settings(
            &mut koko,
            &mut store,
            "integrationsAgent",
            &[Value::str(bogus)],
        );
        settings(
            &mut koko,
            &mut store,
            "integrationsKind",
            &[Value::str(bogus)],
        );
    }
    for bogus in ["bogus", "Enabled", "none"] {
        settings(&mut koko, &mut store, "skillsFilter", &[Value::str(bogus)]);
        settings(&mut koko, &mut store, "pluginsFilter", &[Value::str(bogus)]);
    }
    for args in bogus_text() {
        settings(&mut koko, &mut store, "integrationsSearch", &args);
        settings(&mut koko, &mut store, "skillsSearch", &args);
        settings(&mut koko, &mut store, "pluginsSearch", &args);
    }
    let page = &koko.settings_page;
    assert_eq!(page.integrations_agent, "codex");
    assert_eq!(page.integrations_project, "p1");
    assert_eq!(page.integrations_kind, "connectors");
    assert_eq!(page.integrations_search, "git");
    assert_eq!(page.skills_filter, "enabled");
    assert_eq!(page.skills_search, "lint");
    assert_eq!(page.plugins_filter, "disabled");
    assert_eq!(page.plugins_search, "fmt");
    assert_eq!(page.projects_selected, "p2");
    assert!(page.worktrees_loaded);
    settings(
        &mut koko,
        &mut store,
        "integrationsKind",
        &[Value::str("plugins")],
    );
    assert_eq!(koko.settings_page.integrations_kind, "plugins");
    settings(&mut koko, &mut store, "skillsSearch", &[Value::str("")]);
    assert_eq!(koko.settings_page.skills_search, "");
}

#[test]
fn integrations_calls_bogus_id_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.integrations = vec![json!({"id": "int-1", "enabled": true})];
    koko.settings_page.projects_selected = "p1".to_string();
    for source in [
        "integrationsChange",
        "integrationsLogin",
        "skillsCopy",
        "skillsCopyMissing",
        "pluginsCopy",
        "worktreeUsage",
        "worktreeClean",
    ] {
        for args in bogus_id() {
            settings(&mut koko, &mut store, source, &args);
        }
    }
    // A stale id naming no listed integration sent an
    // "enable" for a row that is not there.
    settings(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("gone")],
    );
    assert_eq!(koko.settings_page.integrations_busy, "");
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("int-1")],
    );
    assert_eq!(koko.settings_page.integrations_busy, "int-1");
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn computer_notes_bogus_keep_draft_and_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.computer_notes = vec![
        json!({"id": "n1", "app": "Mail", "text": "be brief"}),
        json!({"id": "n2", "app": "Notes", "text": "other"}),
    ];
    koko.settings_page.note_edit = "n1".to_string();
    koko.settings_page.note_text = "draft".to_string();
    for args in bogus_id() {
        settings(&mut koko, &mut store, "computerNoteEdit", &args);
        settings(&mut koko, &mut store, "computerNoteSave", &args);
        settings(&mut koko, &mut store, "computerNoteDelete", &args);
        assert_eq!(koko.settings_page.note_edit, "n1", "{args:?}");
        assert_eq!(koko.settings_page.note_text, "draft", "{args:?}");
    }
    // A stale id naming no note wiped the editor or sent a
    // save/delete for a note that is not there.
    for source in ["computerNoteEdit", "computerNoteSave", "computerNoteDelete"] {
        settings(&mut koko, &mut store, source, &[Value::str("gone")]);
        assert_eq!(koko.settings_page.note_edit, "n1", "{source}");
        assert_eq!(koko.settings_page.note_text, "draft", "{source}");
    }
    // Bogus editor text, and text for a different note than
    // the one being edited, wiped the draft.
    for args in [
        vec![Value::str("n1")],
        vec![Value::str("n1"), Value::Number(1.0)],
        vec![Value::str("n2"), Value::str("stale typing")],
    ] {
        settings(&mut koko, &mut store, "computerNoteText", &args);
        assert_eq!(koko.settings_page.note_text, "draft", "{args:?}");
    }
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "computerNoteText",
        &[Value::str("n1"), Value::str("real")],
    );
    assert_eq!(koko.settings_page.note_text, "real");
    settings(
        &mut koko,
        &mut store,
        "computerNoteSave",
        &[Value::str("n1")],
    );
    assert_eq!(koko.settings_page.note_edit, "");
    assert_eq!(staged_texts(&store).len(), 1);
    settings(
        &mut koko,
        &mut store,
        "computerNoteEdit",
        &[Value::str("n2")],
    );
    assert_eq!(koko.settings_page.note_text, "other");
}

#[test]
fn computer_setup_and_allowed_bogus_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        serde_json::from_value(json!({
            "computer_use": {"allowed_apps": ["Mail", "Notes"]}
        }))
        .expect("settings doc"),
    ));
    for args in bogus_id() {
        settings(&mut koko, &mut store, "computerSetup", &args);
        settings(&mut koko, &mut store, "computerAllowedRemove", &args);
    }
    settings(
        &mut koko,
        &mut store,
        "computerSetup",
        &[Value::str("bogus")],
    );
    // Removing an app that is not allowed rewrote the list.
    settings(
        &mut koko,
        &mut store,
        "computerAllowedRemove",
        &[Value::str("Calendar")],
    );
    assert!(staged_texts(&store).is_empty());
    let doc = koko.settings_page.doc();
    assert_eq!(
        doc.extra["computer_use"]["allowed_apps"],
        json!(["Mail", "Notes"])
    );
    settings(
        &mut koko,
        &mut store,
        "computerSetup",
        &[Value::str("install")],
    );
    settings(
        &mut koko,
        &mut store,
        "computerAllowedRemove",
        &[Value::str("Mail")],
    );
    let doc = koko.settings_page.doc();
    assert_eq!(doc.extra["computer_use"]["allowed_apps"], json!(["Notes"]));
}

#[test]
fn antigravity_key_bogus_keeps_saved_key_flag() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        serde_json::from_value(json!({"antigravity": {"has_api_key": true}}))
            .expect("settings doc"),
    ));
    // A bogus key read as "" and persisted has_api_key false.
    for args in bogus_text() {
        settings(&mut koko, &mut store, "antigravityKey", &args);
        let doc = koko.settings_page.doc();
        assert_eq!(
            doc.extra["antigravity"]["has_api_key"],
            json!(true),
            "{args:?}"
        );
    }
    settings(&mut koko, &mut store, "antigravityKey", &[Value::str("")]);
    let doc = koko.settings_page.doc();
    assert_eq!(doc.extra["antigravity"]["has_api_key"], json!(false));
}

#[test]
fn machine_switches_bogus_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // A bogus switch read as off: exposure disconnected,
    // networking disabled, updates unfollowed.
    for source in [
        "exposureToggle",
        "machinesEnabled",
        "machinesFollowUpdates",
        "machinesKeepReachable",
    ] {
        for args in [vec![], vec![Value::str("true")], vec![Value::Number(1.0)]] {
            settings(&mut koko, &mut store, source, &args);
        }
    }
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "machinesEnabled",
        &[Value::Bool(true)],
    );
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn machine_calls_bogus_id_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.network_status = Some(json!({
        "members": [{"machine_id": "m1", "paused": false}]
    }));
    for source in [
        "tokenRevoke",
        "harnessUpdate",
        "machinePause",
        "machineAddFound",
        "machineMergeFound",
        "outboxRetry",
        "outboxCancel",
    ] {
        for args in bogus_id() {
            settings(&mut koko, &mut store, source, &args);
        }
    }
    // A stale machine id read as not-paused and sent a pause.
    settings(&mut koko, &mut store, "machinePause", &[Value::str("gone")]);
    assert!(koko.settings_page.harness_busy.is_empty());
    assert!(staged_texts(&store).is_empty());
    settings(&mut koko, &mut store, "machinePause", &[Value::str("m1")]);
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn exposure_mode_and_machine_rename_bogus_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for args in bogus_id() {
        settings(&mut koko, &mut store, "exposureMode", &args);
    }
    settings(
        &mut koko,
        &mut store,
        "exposureMode",
        &[Value::str("bogus")],
    );
    for args in [
        vec![],
        vec![Value::str("m1")],
        vec![Value::str("m1"), Value::Number(1.0)],
        vec![Value::str(""), Value::str("name")],
    ] {
        settings(&mut koko, &mut store, "machineRename", &args);
    }
    assert!(staged_texts(&store).is_empty());
    settings(
        &mut koko,
        &mut store,
        "exposureMode",
        &[Value::str("magic_dns_ws")],
    );
    settings(
        &mut koko,
        &mut store,
        "machineRename",
        &[Value::str("m1"), Value::str("laptop")],
    );
    assert_eq!(staged_texts(&store).len(), 2);
}

#[test]
fn pairing_address_and_join_fields_bogus_keep_drafts() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.pairing.address = "box.local".to_string();
    koko.settings_page.join_code = "123456".to_string();
    koko.settings_page.join_address = "box.local:1".to_string();
    koko.settings_page.remove_machine = "m1".to_string();
    koko.settings_page.remove_stolen = true;
    for args in bogus_text() {
        settings(&mut koko, &mut store, "pairingAddress", &args);
        assert_eq!(koko.settings_page.pairing.address, "box.local", "{args:?}");
    }
    // An unknown join field defaulted to the address field
    // and overwrote it; bogus text wiped either draft.
    for args in [
        vec![],
        vec![Value::str("code")],
        vec![Value::str("code"), Value::Number(1.0)],
        vec![Value::str("address"), Value::Bool(true)],
        vec![Value::str("bogus"), Value::str("x")],
        vec![Value::str(""), Value::str("x")],
    ] {
        settings(&mut koko, &mut store, "machineJoinField", &args);
        assert_eq!(koko.settings_page.join_code, "123456", "{args:?}");
        assert_eq!(koko.settings_page.join_address, "box.local:1", "{args:?}");
    }
    // A bogus remove target cleared the pending choice and
    // the stolen checkbox with it.
    for args in bogus_id() {
        settings(&mut koko, &mut store, "machineRemoveOpen", &args);
        assert_eq!(koko.settings_page.remove_machine, "m1", "{args:?}");
        assert!(koko.settings_page.remove_stolen, "{args:?}");
    }
    settings(
        &mut koko,
        &mut store,
        "machineJoinField",
        &[Value::str("code"), Value::str("654321")],
    );
    assert_eq!(koko.settings_page.join_code, "654321");
    settings(
        &mut koko,
        &mut store,
        "machineRemoveOpen",
        &[Value::str("m2")],
    );
    assert_eq!(koko.settings_page.remove_machine, "m2");
    assert!(!koko.settings_page.remove_stolen);
    settings(&mut koko, &mut store, "pairingAddress", &[Value::str("")]);
    assert_eq!(koko.settings_page.pairing.address, "");
}
