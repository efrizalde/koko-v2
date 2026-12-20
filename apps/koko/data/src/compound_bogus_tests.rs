//! Bogus-arg tests for compound identities and blank
//! names/paths the earlier rounds missed: a `kind:instance`
//! account id or dotted settings path can pass the
//! whole-string canonical check while one segment is padded
//! (`"claude: default"`, `"background. session_idle_minutes"`),
//! riding to the daemon or into the settings extras as a
//! junk twin; blank rename/create names, bogus account
//! colors, whitespace worktree/project paths, and a
//! whitespace antigravity key likewise acted on nothing the
//! user picked. Every arm below must act on nothing; real
//! ids, names, and paths still apply.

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

fn with_settings_store(koko: &mut Koko) {
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
}

#[test]
fn padded_settings_path_segments_persist_nothing() {
    let mut koko = live_koko();
    with_settings_store(&mut koko);
    let mut store = Store::default();
    let before = serde_json::to_value(koko.settings_page.doc()).unwrap();
    for path in [
        " orchestration.max_depth",
        "orchestration. max_depth",
        "background.session_idle_minutes ",
        "disabled_providers. codex",
        "coordinator_mcp_servers.claude. fs",
        "compaction.auto_compact_tokens. claude-code",
        "network. enabled",
        "providers. omp.env.OMP_PROFILE",
        " ",
        ".",
        "a..b",
    ] {
        settings(
            &mut koko,
            &mut store,
            "settingsEdit",
            &[Value::str(path), Value::str("true")],
        );
        settings(
            &mut koko,
            &mut store,
            "settingsToggle",
            &[Value::str(path), Value::Bool(true)],
        );
        settings(
            &mut koko,
            &mut store,
            "settingsNumber",
            &[Value::str(path), Value::Number(9_999.0)],
        );
    }
    assert_eq!(
        serde_json::to_value(koko.settings_page.doc()).unwrap(),
        before,
        "a padded segment persisted a junk twin"
    );
    assert!(koko.settings_page.row_status.is_empty());
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A real path still edits.
    settings(
        &mut koko,
        &mut store,
        "settingsEdit",
        &[Value::str("bogus_toggle"), Value::str("true")],
    );
    assert_eq!(
        koko.settings_page.doc().extra.get("bogus_toggle"),
        Some(&json!(true))
    );
}

#[test]
fn omp_padded_pick_and_noncanonical_compaction_counts_keep_values() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    let mut store = Store::default();
    let omp = "providers.omp.env.OMP_PROFILE";
    let profile = |koko: &Koko| {
        koko.settings_page
            .doc()
            .providers
            .get("omp")
            .and_then(|provider| provider.env.get("OMP_PROFILE"))
            .cloned()
            .unwrap_or_default()
    };
    settings(
        &mut koko,
        &mut store,
        "settingsEdit",
        &[Value::str(omp), Value::str("work")],
    );
    assert_eq!(profile(&koko), "work");
    for bogus in [" home ", " ", "environment "] {
        settings(
            &mut koko,
            &mut store,
            "settingsEdit",
            &[Value::str(omp), Value::str(bogus)],
        );
        assert_eq!(profile(&koko), "work", "{bogus:?} stored verbatim");
    }
    let path = "compaction.auto_compact_tokens.claude-code";
    let tokens = |koko: &Koko| {
        serde_json::to_value(koko.settings_page.doc()).unwrap()["compaction"]["auto_compact_tokens"]
            ["claude-code"]
            .clone()
    };
    settings(
        &mut koko,
        &mut store,
        "settingsEdit",
        &[Value::str(path), Value::str("200000")],
    );
    assert_eq!(tokens(&koko), json!(200_000));
    for bogus in ["+300000", "0300000"] {
        settings(
            &mut koko,
            &mut store,
            "settingsEdit",
            &[Value::str(path), Value::str(bogus)],
        );
        assert_eq!(tokens(&koko), json!(200_000), "{bogus:?} replaced it");
    }
}

#[test]
fn padded_account_id_halves_act_on_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.selected_account = "claude-code:default".to_string();
    koko.settings_page.remove_account = "claude-code:default".to_string();
    koko.settings_page.sign_out_account = "claude-code:default".to_string();
    koko.settings_page.projects_account = "claude-code:default".to_string();
    for id in [
        "claude-code: default",
        "claude-code :default",
        "claude-code:",
        ":default",
        "claude-code",
    ] {
        for source in [
            "accountSelect",
            "accountRemove",
            "accountSignOut",
            "accountProjectsOpen",
        ] {
            settings(&mut koko, &mut store, source, &[Value::str(id)]);
        }
        assert_eq!(koko.settings_page.selected_account, "claude-code:default");
        assert_eq!(koko.settings_page.remove_account, "claude-code:default");
        assert_eq!(koko.settings_page.sign_out_account, "claude-code:default");
        assert_eq!(koko.settings_page.projects_account, "claude-code:default");
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A real id still selects and asks for usage.
    settings(
        &mut koko,
        &mut store,
        "accountSelect",
        &[Value::str("codex:work")],
    );
    assert_eq!(koko.settings_page.selected_account, "codex:work");
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn blank_names_and_bogus_colors_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for name in ["", " ", " \t"] {
        settings(
            &mut koko,
            &mut store,
            "accountRename",
            &[Value::str("claude-code:default"), Value::str(name)],
        );
        settings(
            &mut koko,
            &mut store,
            "accountCreate",
            &[Value::str("claude-code"), Value::str(name)],
        );
        settings(
            &mut koko,
            &mut store,
            "machineRename",
            &[Value::str("m1"), Value::str(name)],
        );
        settings(
            &mut koko,
            &mut store,
            "acpAddLocal",
            &[Value::str(name), Value::str("agent-bin"), Value::str("")],
        );
    }
    for program in ["", " "] {
        settings(
            &mut koko,
            &mut store,
            "acpOwn",
            &[Value::str("agent1"), Value::str(program)],
        );
        settings(
            &mut koko,
            &mut store,
            "acpAddLocal",
            &[Value::str("Mine"), Value::str(program), Value::str("")],
        );
    }
    for color in ["", " ", " blue", "blue "] {
        settings(
            &mut koko,
            &mut store,
            "accountColor",
            &[Value::str("claude-code:default"), Value::str(color)],
        );
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // Real name/color still send.
    settings(
        &mut koko,
        &mut store,
        "accountRename",
        &[Value::str("claude-code:default"), Value::str("Work")],
    );
    settings(
        &mut koko,
        &mut store,
        "accountColor",
        &[Value::str("claude-code:default"), Value::str("teal")],
    );
    assert_eq!(staged_texts(&store).len(), 2);
}

#[test]
fn blank_paths_and_whitespace_key_act_on_nothing() {
    let mut koko = live_koko();
    with_settings_store(&mut koko);
    let mut store = Store::default();
    koko.settings_page.projects_account = "claude-code:default".to_string();
    for path in ["", " ", " \t"] {
        settings(&mut koko, &mut store, "worktreeUsage", &[Value::str(path)]);
        settings(&mut koko, &mut store, "worktreeClean", &[Value::str(path)]);
    }
    for paths in ["[\"\"]", "[\"/real\", \" \"]"] {
        settings(
            &mut koko,
            &mut store,
            "accountProjectsSave",
            &[Value::str("claude-code:default"), Value::str(paths)],
        );
        assert_eq!(
            koko.settings_page.projects_account, "claude-code:default",
            "{paths} filed a blank folder"
        );
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A whitespace key clears like "" instead of reading
    // as a real key (the clear itself still writes).
    settings(&mut koko, &mut store, "antigravityKey", &[Value::str("  ")]);
    assert_eq!(
        koko.settings_page.doc().extra["antigravity"]["has_api_key"],
        json!(false),
        "a whitespace key read as a real key"
    );
    let mut store = Store::default();
    // Onboarding picker: whitespace folder/path names nothing.
    koko.onboarding_mutation(&mut store, "addProjectOpenFolder", &[Value::str("  ")])
        .unwrap();
    assert!(!koko.onboarding.add_project.loading);
    koko.onboarding.add_project.path = "   ".to_string();
    koko.onboarding_mutation(&mut store, "addProjectAdd", &[])
        .unwrap();
    assert!(koko.onboarding.projects.candidates.is_empty());
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A real worktree path still sends.
    settings(
        &mut koko,
        &mut store,
        "worktreeUsage",
        &[Value::str("/tmp/wt")],
    );
    assert_eq!(staged_texts(&store).len(), 1);
}
