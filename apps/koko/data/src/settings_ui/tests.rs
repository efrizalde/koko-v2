use super::*;
use koko_core::settings::MaskState;
use koko_core::settings_model::SETTINGS_TABS;

fn ctx() -> SettingsCtx {
    SettingsCtx {
        providers: vec![ProviderStatus {
            kind: "claude-code".to_string(),
            display_name: "Claude Code".to_string(),
            available: true,
            binary_path: Some("/usr/bin/claude".to_string()),
            version: Some("1.0".to_string()),
            unavailable_reason: None,
            supported_permission_modes: Vec::new(),
            supports_fork: false,
            supports_model_switch: false,
            supports_effort_switch: false,
            supported_efforts: Vec::new(),
            models: Vec::new(),
            instances: Vec::new(),
        }],
        projects: vec![("p1".to_string(), "Alpha".to_string(), "/alpha".to_string())],
        machine_name: "This computer".to_string(),
        local_daemon: true,
        accounts_login_handoff: false,
        editors: vec!["Code".to_string()],
        connected: true,
        app_version: "1.0".to_string(),
        daemon_version: "0.1.6".to_string(),
        privacy: PrivacyMask::default(),
    }
}

fn loaded_ui() -> SettingsUi {
    SettingsUi {
        store: Some(SettingsStore::new(Settings::default())),
        prefs_loaded: true,
        providers_loaded: true,
        ..SettingsUi::default()
    }
}

#[test]
fn tab_catalog_has_fifteen_tabs() {
    assert_eq!(SETTINGS_TABS.len(), 15);
    let ui = SettingsUi::default();
    assert_eq!(ui.tabs().len(), 15);
}

#[test]
fn search_filters_tabs() {
    let ui = SettingsUi {
        search: "appearance".to_string(),
        ..SettingsUi::default()
    };
    let tabs = ui.tabs();
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].id, "appearance");
}

#[test]
fn general_rows_carry_verbatim_copy() {
    let ui = loaded_ui();
    let sections = ui.sections(&ctx());
    let titles: Vec<&str> = sections
        .iter()
        .flat_map(|section| section.rows.iter().map(|row| row.title.as_str()))
        .collect();
    assert!(titles.contains(&"Default agent"));
    assert!(titles.contains(&"Use a worktree for new threads"));
    let permissions = sections
        .iter()
        .flat_map(|section| &section.rows)
        .find(|row| row.id == "permissions")
        .expect("permissions row");
    assert_eq!(
        permissions.description,
        "Asks before every edit, command, and network call."
    );
    assert_eq!(permissions.test_id, "settings-permissions");
}

#[test]
fn background_rows_use_reference_labels() {
    let mut ui = loaded_ui();
    ui.tab = SettingsTab::Background;
    let sections = ui.sections(&ctx());
    let titles: Vec<&str> = sections[0]
        .rows
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert!(titles.contains(&"Release idle agents after"));
    assert!(titles.contains(&"Keep idle agents warm"));
    assert!(titles.contains(&"Exit the daemon after"));
}

#[test]
fn mixed_mark_surfaces_on_shared_rows() {
    let mut ui = loaded_ui();
    ui.network_fields = vec![NetworkField {
        path: "default_provider".to_string(),
        values: vec![
            NetworkFieldValue {
                machine_id: "a".to_string(),
                machine_name: "Studio".to_string(),
                is_self: true,
                value: Some(json!("claude-code")),
            },
            NetworkFieldValue {
                machine_id: "b".to_string(),
                machine_name: "Laptop".to_string(),
                is_self: false,
                value: Some(json!("codex")),
            },
        ],
        pending_machines: Vec::new(),
    }];
    let sections = ui.sections(&ctx());
    let row = sections
        .iter()
        .flat_map(|section| &section.rows)
        .find(|row| row.id == "default-agent")
        .expect("default agent row");
    assert!(row.mixed);
    assert_eq!(row.mixed_items.len(), 2);
    assert!(row.mixed_lines.contains("Studio (this computer)"));
}

#[test]
fn storage_states_render_honestly() {
    let mut ui = loaded_ui();
    ui.tab = SettingsTab::Storage;
    let sections = ui.sections(&ctx());
    assert_eq!(
        sections[0].rows[0].title,
        "Koko could not read the sizes. Reopen this page to try again."
    );
    ui.storage = Some(StorageStats {
        total_bytes: 15_000_000,
        categories: vec![
            json!({ "id": "database", "bytes": 10_000_000 }),
            json!({ "id": "assets", "bytes": 5_000_000 }),
        ],
        extra: [("reclaimable_bytes".to_string(), json!(100_000_000))]
            .into_iter()
            .collect(),
    });
    ui.storage_phase = StoragePhase::Ready;
    let sections = ui.sections(&ctx());
    let reclaim = sections[0]
        .rows
        .iter()
        .find(|row| row.id == "storage-reclaim")
        .expect("reclaim row");
    assert!(reclaim.description.contains("Compacts the database"));
    assert!(!reclaim.disabled);
}

#[test]
fn pairing_elevated_blocks_create() {
    let mut ui = loaded_ui();
    ui.pairing.role = "admin".to_string();
    let view = ui.state_view(&ctx());
    assert!(view.pairing_create_disabled);
    ui.pairing.allow_elevated = true;
    assert!(!ui.state_view(&ctx()).pairing_create_disabled);
}

#[test]
fn orchestration_defaults_match_reference() {
    let view = orchestration_view(&Settings::default());
    assert_eq!(view.max_active_children, 4);
    assert_eq!(view.lead_max_children, 6);
    assert_eq!(view.max_depth, 2);
    assert_eq!(view.rotation_budget, 200_000);
}

#[test]
fn format_bytes_is_human() {
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KB");
}

#[test]
fn worktree_lines_are_verbatim() {
    let line = worktree_clean_line(&json!({
        "freed_bytes": 0,
        "removed": false,
        "kept": [{ "path": "target", "reason": "git tracks files in it" }],
    }));
    assert!(line.contains("Nothing to remove."));
    assert!(line.contains("Kept target: git tracks files in it."));
}

#[test]
fn account_rows_mask_email_when_privacy_on() {
    let ui = SettingsUi {
        accounts_loaded: true,
        accounts: vec![
            serde_json::from_value(json!({
                "provider": {"kind": "claude-code", "instance": "default"},
                "name": "Claude",
                "identity": {"email": "grope@example.com", "plan": "Max"},
                "status": "signed_in",
            }))
            .expect("account summary"),
        ],
        ..Default::default()
    };
    let mut masked = ctx();
    masked.privacy.set(MaskState::Masked);
    let sections = ui.accounts_sections(&masked);
    let desc = &sections[0]
        .rows
        .iter()
        .find(|row| row.control == "account" && row.title == "Claude")
        .expect("account row")
        .description;
    assert!(!desc.contains("grope@example.com"), "{desc}");
    assert!(desc.contains("Max"), "{desc}");
    let plain = ui.accounts_sections(&ctx());
    assert!(
        plain[0]
            .rows
            .iter()
            .any(|row| row.description.contains("grope@example.com"))
    );
}

#[test]
fn pairing_and_device_codes_mask_when_privacy_on() {
    let mut ui = loaded_ui();
    ui.pairing.open = true;
    ui.pairing.code = "123 456".to_string();
    ui.add_account.user_code = "WXYZ-9876".to_string();
    let mut masked = ctx();
    masked.privacy.set(MaskState::Masked);
    let view = ui.state_view(&masked);
    assert!(!view.pairing_code.contains("123"), "{}", view.pairing_code);
    assert!(!view.add_account_user_code.contains("WXYZ"));
    let rows = ui.pairing_rows("this machine", masked.privacy);
    let code_row = rows
        .iter()
        .find(|row| row.id == "pairing-code")
        .expect("pairing code row");
    assert!(!code_row.title.contains("123"), "{}", code_row.title);
    // Display-only: stored codes still copy/submit verbatim,
    // and unmasked rendering is unchanged.
    assert_eq!(ui.pairing.code, "123 456");
    assert_eq!(ui.state_view(&ctx()).pairing_code, "123 456");
    assert_eq!(ui.state_view(&ctx()).add_account_user_code, "WXYZ-9876");
}

#[test]
fn remote_login_page_is_not_linked_while_return_is_owed() {
    let mut ui = loaded_ui();
    ui.add_account.open = true;
    ui.add_account.kind = "claude-code".to_string();
    ui.add_account.phase = "waiting".to_string();
    ui.add_account.url = "https://example.com/authorize".to_string();
    ui.add_account.handoff_port = 4317;
    let mut remote = ctx();
    remote.local_daemon = false;
    remote.machine_name = "desk".to_string();
    let view = ui.state_view(&remote);
    assert_eq!(view.add_account_url, "");
    assert!(
        view.add_account_login_note.contains("localhost:4317"),
        "{}",
        view.add_account_login_note
    );
    assert!(view.add_account_login_note.contains("desk"));
    // Locally the same progress links the page as before.
    let local = ui.state_view(&ctx());
    assert_eq!(local.add_account_url, "https://example.com/authorize");
    assert_eq!(local.add_account_login_note, "");
    // A settled login no longer owes a return.
    ui.add_account.phase = "signed_in".to_string();
    assert_eq!(ui.state_view(&remote).add_account_login_note, "");
}
