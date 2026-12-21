//! Bogus-arg tests for the settings panel, onboarding login /
//! add-project, attachment, and shell pick arms: a missing or
//! non-bool privacy-mask arg read as off (unmasking and
//! persisting), an unknown icon pack reset the chosen pack to
//! the default, missing search/status/path text wiped the
//! live value, a missing settings-edit value persisted "",
//! an empty login code burned a sign-in attempt, an empty
//! attachment path queued a copyFile from "", and empty
//! thread/project/machine/terminal/changes ids selected,
//! fetched, or sent against nothing. Every arm below must
//! act on nothing; explicit clears still clear.

use super::*;
use crate::shell_ui::{ArchivedRow, ForkUi};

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

fn bogus_text() -> [Vec<Value>; 3] {
    [vec![], vec![Value::Number(7.0)], vec![Value::Bool(true)]]
}

#[test]
fn privacy_mask_bogus_arg_keeps_mask_and_persists_nothing() {
    let mut koko = Koko::default();
    let answer = koko
        .m6_settings_answer(
            &mut Store::default(),
            "setPrivacyMask",
            &[Value::Bool(true)],
        )
        .unwrap();
    // Pre-load the arm issues the prefs read, not a
    // write over the not-yet-loaded file; the persist
    // flushes from the load parse.
    assert!(matches!(answer, Answer::Later(_)), "mask on reads first");
    assert!(koko.settings_panel.privacy.enabled());
    let answer = koko
        .m6_settings_parse(
            "setPrivacyMask",
            Outcome::Storage(
                json!({ "base64": base64_encode(b"{}"), "ok": true })
                    .to_string()
                    .into_bytes(),
            ),
        )
        .unwrap();
    assert!(matches!(answer, Answer::Later(_)), "owed persist flushes");
    assert!(koko.settings_panel.prefs_loaded);
    assert!(koko.settings_panel.privacy.enabled(), "edit stands");
    for args in [
        vec![],
        vec![Value::Number(0.0)],
        vec![Value::str("false")],
        vec![Value::str("")],
    ] {
        let answer = koko
            .m6_settings_answer(&mut Store::default(), "setPrivacyMask", &args)
            .unwrap();
        assert!(
            matches!(answer, Answer::Now(_)),
            "{args:?} persisted an unmasking"
        );
        assert!(koko.settings_panel.privacy.enabled(), "{args:?} unmasked");
    }
    // An explicit false still unmasks (and persists).
    let answer = koko
        .m6_settings_answer(
            &mut Store::default(),
            "setPrivacyMask",
            &[Value::Bool(false)],
        )
        .unwrap();
    assert!(matches!(answer, Answer::Later(_)));
    assert!(!koko.settings_panel.privacy.enabled());
}

#[test]
fn icon_pack_bogus_pick_keeps_chosen_pack() {
    let mut koko = Koko::default();
    let answer = koko
        .m6_settings_answer(
            &mut Store::default(),
            "pickIconPack",
            &[Value::str("kawaii")],
        )
        .unwrap();
    assert!(matches!(answer, Answer::Later(_)), "real pick persists");
    assert_eq!(koko.settings_panel.icons.selected(), "kawaii");
    for args in [
        vec![],
        vec![Value::Number(7.0)],
        vec![Value::str("")],
        vec![Value::str("  ")],
        vec![Value::str("no-such-pack")],
    ] {
        let answer = koko
            .m6_settings_answer(&mut Store::default(), "pickIconPack", &args)
            .unwrap();
        assert!(matches!(answer, Answer::Now(_)), "{args:?} persisted");
        assert_eq!(
            koko.settings_panel.icons.selected(),
            "kawaii",
            "{args:?} reset the pack"
        );
    }
}

#[test]
fn settings_search_bogus_arg_keeps_query() {
    let mut koko = Koko::default();
    koko.settings_panel.search = "privacy".to_string();
    koko.settings_page.search = "theme".to_string();
    for args in bogus_text() {
        koko.m6_settings_answer(&mut Store::default(), "settingsPanelSearch", &args)
            .unwrap();
        koko.settings_answer(&mut Store::default(), "settingsSearch", &args)
            .unwrap();
    }
    assert_eq!(koko.settings_panel.search, "privacy");
    assert_eq!(koko.settings_page.search, "theme");
    // Explicit "" still clears both.
    koko.m6_settings_answer(
        &mut Store::default(),
        "settingsPanelSearch",
        &[Value::str("")],
    )
    .unwrap();
    koko.settings_answer(&mut Store::default(), "settingsSearch", &[Value::str("")])
        .unwrap();
    assert_eq!(koko.settings_panel.search, "");
    assert_eq!(koko.settings_page.search, "");
}

#[test]
fn settings_edit_missing_value_persists_nothing() {
    let mut koko = Koko::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
    let value = |koko: &Koko| koko.settings_page.doc().extra.get("bogus_edit").cloned();
    koko.settings_answer(
        &mut Store::default(),
        "settingsEdit",
        &[Value::str("bogus_edit"), Value::str("\"kept\"")],
    )
    .unwrap();
    assert_eq!(value(&koko), Some(json!("kept")));
    for args in [
        vec![Value::str("bogus_edit")],
        vec![Value::str("bogus_edit"), Value::Number(7.0)],
        vec![Value::str("bogus_edit"), Value::Bool(false)],
    ] {
        koko.settings_answer(&mut Store::default(), "settingsEdit", &args)
            .unwrap();
        assert_eq!(value(&koko), Some(json!("kept")), "{args:?} overwrote");
    }
    // An explicit "" still clears a text setting.
    koko.settings_answer(
        &mut Store::default(),
        "settingsEdit",
        &[Value::str("bogus_edit"), Value::str("")],
    )
    .unwrap();
    assert_eq!(value(&koko), Some(json!("")));
}

#[test]
fn settings_local_file_editor_bogus_text_keeps_editor() {
    let mut koko = Koko::default();
    koko.settings_page.prefs.file_editor = Some("code".to_string());
    for args in [
        vec![Value::str("fileEditor")],
        vec![Value::str("fileEditor"), Value::Number(7.0)],
        vec![Value::str("fileEditor"), Value::Bool(false)],
    ] {
        koko.settings_answer(&mut Store::default(), "settingsLocal", &args)
            .unwrap();
        assert_eq!(
            koko.settings_page.prefs.file_editor.as_deref(),
            Some("code"),
            "{args:?} cleared the editor"
        );
    }
    // An explicit "" is the clear row.
    koko.settings_answer(
        &mut Store::default(),
        "settingsLocal",
        &[Value::str("fileEditor"), Value::str("")],
    )
    .unwrap();
    assert_eq!(koko.settings_page.prefs.file_editor, None);
}

#[test]
fn settings_status_bogus_arg_keeps_status_and_busy() {
    let mut koko = Koko::default();
    koko.settings_page.notification_status = "granted".to_string();
    koko.settings_page.notification_busy = true;
    koko.settings_page.app_update_status = "checking".to_string();
    koko.settings_page.app_update_busy = true;
    koko.settings_page.cli_status = "installed".to_string();
    koko.settings_page.cli_busy = true;
    for source in [
        "settingsNotificationStatus",
        "settingsAppUpdate",
        "settingsCli",
    ] {
        for args in bogus_text() {
            koko.settings_answer(&mut Store::default(), source, &args)
                .unwrap();
        }
    }
    assert_eq!(koko.settings_page.notification_status, "granted");
    assert!(koko.settings_page.notification_busy);
    assert_eq!(koko.settings_page.app_update_status, "checking");
    assert!(koko.settings_page.app_update_busy);
    assert_eq!(koko.settings_page.cli_status, "installed");
    assert!(koko.settings_page.cli_busy);
    // A real host report still lands and clears busy.
    koko.settings_answer(&mut Store::default(), "settingsCli", &[Value::str("done")])
        .unwrap();
    assert_eq!(koko.settings_page.cli_status, "done");
    assert!(!koko.settings_page.cli_busy);
}

#[test]
fn onboarding_login_input_empty_code_sends_nothing() {
    let mut koko = live_koko();
    koko.onboarding.login_id = "login-1".to_string();
    for args in [
        vec![],
        vec![Value::Number(123_456.0)],
        vec![Value::str("")],
        vec![Value::str("   ")],
    ] {
        let mut store = Store::default();
        koko.onboarding_mutation(&mut store, "onboardingLoginInput", &args)
            .unwrap();
        assert!(
            staged_texts(&store).is_empty(),
            "{args:?} sent a login input"
        );
    }
    // No live login: even a real code sends nothing.
    koko.onboarding.login_id.clear();
    let mut store = Store::default();
    koko.onboarding_mutation(&mut store, "onboardingLoginInput", &[Value::str("123456")])
        .unwrap();
    assert!(staged_texts(&store).is_empty());
    // A real code on a live login still sends.
    koko.onboarding.login_id = "login-1".to_string();
    let mut store = Store::default();
    koko.onboarding_mutation(&mut store, "onboardingLoginInput", &[Value::str("123456")])
        .unwrap();
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1);
    assert!(
        frames[0].contains("providers.accounts.login.input"),
        "{frames:?}"
    );
    assert!(frames[0].contains("123456"), "{frames:?}");
}

#[test]
fn add_project_bogus_path_keeps_typed_path_and_browses_nothing() {
    let mut koko = live_koko();
    koko.onboarding.add_project.path = "/tmp/work".to_string();
    koko.onboarding.add_project.problem = "kept".to_string();
    for args in bogus_text() {
        koko.onboarding_mutation(&mut Store::default(), "addProjectPath", &args)
            .unwrap();
        let mut store = Store::default();
        koko.onboarding_mutation(&mut store, "addProjectOpenFolder", &args)
            .unwrap();
        assert!(staged_texts(&store).is_empty(), "{args:?} browsed");
    }
    assert_eq!(koko.onboarding.add_project.path, "/tmp/work");
    assert!(!koko.onboarding.add_project.loading);
    assert_eq!(koko.onboarding.add_project.problem, "kept");
    // An explicit "" path still clears; the home row browses.
    koko.onboarding_mutation(&mut Store::default(), "addProjectPath", &[Value::str("")])
        .unwrap();
    assert_eq!(koko.onboarding.add_project.path, "");
    let mut store = Store::default();
    koko.onboarding_mutation(&mut store, "addProjectOpenFolder", &[Value::str("")])
        .unwrap();
    assert_eq!(staged_texts(&store).len(), 1);
    assert!(koko.onboarding.add_project.loading);
}

#[test]
fn attachment_empty_path_adds_and_reattaches_nothing() {
    let mut koko = Koko::default();
    // Lines with no source path name no file.
    for joined in ["\tname.txt\t12\ttext/plain", "  \tname.txt", "\t\t0"] {
        koko.composer_answer(
            &mut Store::default(),
            "addAttachment",
            &[Value::str(joined)],
        )
        .unwrap();
    }
    assert!(koko.composer.uploads.is_empty());
    assert!(
        koko.draft().is_none_or(|d| d.attachments.is_empty()),
        "empty-path line attached"
    );
    assert!(!koko.composer.persist_dirty);
    // A real line still attaches.
    koko.composer_answer(
        &mut Store::default(),
        "addAttachment",
        &[Value::str("/tmp/a.txt\ta.txt\t12\ttext/plain")],
    )
    .unwrap();
    assert_eq!(koko.draft().unwrap().attachments.len(), 1);
    assert!(koko.composer.upload_in_flight.is_some());

    // Reattach with an empty path/name keeps the attachment.
    let label = koko.draft().unwrap().attachments[0].label.clone();
    koko.composer.uploads.clear();
    koko.composer.upload_in_flight = None;
    koko.composer.persist_dirty = false;
    for (path, name) in [("", "b.txt"), ("  ", "b.txt"), ("/tmp/b.txt", "")] {
        koko.reattach(&label, path, name, 99, "text/plain");
    }
    let kept = &koko.draft().unwrap().attachments[0];
    assert_eq!(kept.name, "a.txt");
    assert_eq!(kept.size, 12);
    assert!(koko.composer.uploads.is_empty());
    assert!(!koko.composer.persist_dirty);
    // A bogus remove label persists nothing either.
    koko.remove_attachment("no-such-label");
    assert!(!koko.composer.persist_dirty);
    assert_eq!(koko.draft().unwrap().attachments.len(), 1);
}

#[test]
fn shell_empty_id_picks_act_on_nothing() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.shell.archived.open = true;
    koko.shell.archived.rows = vec![ArchivedRow {
        id: "old1".to_string(),
        title: "Old".to_string(),
        detail: String::new(),
        project_name: String::new(),
        updated_at: "2026-12-19T00:00:00Z".to_string(),
    }];
    koko.shell.changes.turn_id = "turn1".to_string();
    koko.shell.changes.commit = "abc123".to_string();
    koko.shell.changes.expanded_path = "src/main.rs".to_string();
    koko.shell.changes.patch_text = "diff".to_string();
    koko.shell.fork = Some(ForkUi {
        mode: "fork",
        thread_id: "t1".to_string(),
        machine_id: None,
        provider_kind: "codex".to_string(),
        note: String::new(),
        note_loading: false,
        push_origin: false,
        provision: false,
        sending: false,
        error: String::new(),
    });
    for (source, args) in [
        ("markUnread", vec![Value::str("")]),
        ("unarchiveThread", vec![Value::str("")]),
        ("archiveUndo", vec![]),
        ("archivedOpenThread", vec![Value::str("")]),
        ("archivedOpenThread", vec![Value::str("unknown")]),
        ("palettePick", vec![Value::str("thread:")]),
        ("palettePick", vec![Value::str("project:")]),
        ("palettePick", vec![Value::str("space:")]),
        ("coordinatorCreate", vec![Value::str("")]),
        ("coordinatorPickProject", vec![Value::str("")]),
        ("forkMachine", vec![Value::str("")]),
        ("terminalClose", vec![Value::str("")]),
        ("changesPickTurn", vec![Value::str("")]),
        ("changesPickCommit", vec![Value::str("")]),
        ("changesFile", vec![Value::str("")]),
    ] {
        let mut store = Store::default();
        koko.shell_answer(&mut store, source, &args)
            .unwrap()
            .unwrap();
        assert!(
            staged_texts(&store).is_empty(),
            "{source} {args:?} sent a frame"
        );
    }
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    assert!(koko.unread.is_empty(), "junk unread persisted");
    assert!(koko.shell.archived.open, "bogus open closed the dialog");
    assert_eq!(koko.shell.archived.rows.len(), 1);
    assert_eq!(koko.shell.active_space, None);
    assert_eq!(koko.draft_project_id, None);
    assert_eq!(koko.shell.changes.turn_id, "turn1");
    assert_eq!(koko.shell.changes.commit, "abc123");
    assert_eq!(koko.shell.changes.expanded_path, "src/main.rs");
    assert_eq!(koko.shell.changes.patch_text, "diff");
    let fork = koko.shell.fork.as_ref().unwrap();
    assert_eq!(fork.machine_id, None);
    assert!(!fork.note_loading);
}

#[test]
fn coordinator_switch_empty_kind_sends_nothing() {
    let mut koko = live_koko();
    // No selected coordinator thread either way; the empty
    // kind must refuse before any switch frame is built.
    let frames = koko.shell_coordinator_switch("", None, None, None);
    assert!(frames.is_empty());
}
