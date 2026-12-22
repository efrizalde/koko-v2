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
fn signed_out_account_rows_do_not_repeat_sign_in_text() {
    let ui = SettingsUi {
        accounts_loaded: true,
        selected_account: "claude-code:@agent".to_string(),
        ..Default::default()
    };
    let sections = ui.accounts_sections(&ctx());
    let rows: Vec<&SettingsRow> = sections.iter().flat_map(|s| &s.rows).collect();
    let none = rows
        .iter()
        .find(|row| row.id == "account-none-claude-code")
        .expect("signed-out row");
    assert_eq!(none.title, "Not signed in");
    assert_eq!(none.status, "");
    let sign_in = rows
        .iter()
        .find(|row| row.id == "account-signin")
        .expect("sign-in row");
    assert_ne!(sign_in.title, sign_in.value);
    assert_eq!(sign_in.value, "Sign in");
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

#[test]
fn wire_names_round_trip_and_unknowns_fall_back() {
    for theme in [
        ThemePreference::Light,
        ThemePreference::Dark,
        ThemePreference::System,
    ] {
        assert_eq!(theme_from_wire(theme_wire(theme)), theme);
    }
    assert_eq!(theme_from_wire("sepia"), ThemePreference::System);
    assert_eq!(theme_from_wire(""), ThemePreference::System);

    for material in [MaterialKind::Solid, MaterialKind::Translucent] {
        assert_eq!(material_from_wire(material_wire(material)), material);
    }
    // Anything not explicitly solid keeps the translucent default.
    assert_eq!(material_from_wire("glass"), MaterialKind::Translucent);

    for density in [
        TranscriptDensity::All,
        TranscriptDensity::HideSuccessful,
        TranscriptDensity::HideAll,
        TranscriptDensity::Minimal,
    ] {
        assert_eq!(density_from_wire(density_wire(density)), density);
    }
    assert_eq!(density_from_wire("verbose"), TranscriptDensity::All);

    for home in [GlobalNotesHome::Shared, GlobalNotesHome::Separate] {
        assert_eq!(notes_home_from_wire(notes_home_wire(home)), home);
    }
    assert_eq!(notes_home_from_wire("cloud"), GlobalNotesHome::Shared);

    for choice in [
        WindowChoice::Solid,
        WindowChoice::TranslucentSidebar,
        WindowChoice::FullTranslucency,
    ] {
        assert_eq!(window_from_wire(window_wire(choice)), choice);
    }
    assert_eq!(
        window_from_wire("sidebar"),
        WindowChoice::TranslucentSidebar
    );
    assert_eq!(window_from_wire("bogus"), WindowChoice::TranslucentSidebar);

    // OlderAfter has no from-wire here; the unknown variant a
    // newer daemon may send renders as the seven-day default.
    assert_eq!(older_after_wire(OlderAfter::Never), "never");
    assert_eq!(older_after_wire(OlderAfter::ThreeDays), "three_days");
    assert_eq!(older_after_wire(OlderAfter::SevenDays), "seven_days");
    assert_eq!(older_after_wire(OlderAfter::ThirtyDays), "thirty_days");
    assert_eq!(older_after_wire(OlderAfter::Unknown), "seven_days");

    assert_eq!(
        background_path(BackgroundField::SessionIdle),
        "background.session_idle_minutes"
    );
    assert_eq!(
        background_path(BackgroundField::MaxIdleSessions),
        "background.max_idle_sessions"
    );
    assert_eq!(
        background_path(BackgroundField::TerminalIdle),
        "background.terminal_idle_minutes"
    );
    assert_eq!(
        background_path(BackgroundField::DaemonIdleExit),
        "background.daemon_idle_exit_minutes"
    );

    assert_eq!(
        parse_permission_mode("accept-edits"),
        PermissionMode::AcceptEdits
    );
    assert_eq!(parse_permission_mode("auto"), PermissionMode::Auto);
    assert_eq!(
        parse_permission_mode("full-access"),
        PermissionMode::FullAccess
    );
    // Unknown modes never widen access: they read as supervised.
    assert_eq!(parse_permission_mode("yolo"), PermissionMode::Supervised);
    assert_eq!(parse_permission_mode(""), PermissionMode::Supervised);
}

#[test]
fn arg_bool_and_parse_edit_value_edges() {
    assert!(arg_bool(&[Value::Bool(true)], 0));
    assert!(!arg_bool(&[Value::Bool(false)], 0));
    assert!(arg_bool(&[Value::Number(1.0)], 0));
    assert!(arg_bool(&[Value::Number(-0.5)], 0));
    assert!(!arg_bool(&[Value::Number(0.0)], 0));
    assert!(arg_bool(&[Value::str("true")], 0));
    assert!(!arg_bool(&[Value::str("True")], 0));
    assert!(!arg_bool(&[Value::str("yes")], 0));
    assert!(!arg_bool(&[], 0));
    assert!(!arg_bool(&[Value::Bool(true)], 3));

    assert_eq!(parse_edit_value("42"), json!(42));
    assert_eq!(parse_edit_value("true"), json!(true));
    assert_eq!(parse_edit_value("null"), Json::Null);
    assert_eq!(parse_edit_value("[1, 2]"), json!([1, 2]));
    assert_eq!(parse_edit_value("\"quoted\""), json!("quoted"));
    // Not JSON: the raw text is the value, verbatim.
    assert_eq!(parse_edit_value("hello world"), json!("hello world"));
    assert_eq!(parse_edit_value(""), json!(""));
    assert_eq!(parse_edit_value("{broken"), json!("{broken"));
}

#[test]
fn tailscale_hint_and_caption_by_state() {
    let off = json!({});
    assert!(tailscale_hint(&off).starts_with("Install Tailscale"));
    let installed = json!({ "tailscale_installed": true });
    assert!(tailscale_hint(&installed).starts_with("Lets phones"));
    let magic = json!({
        "tailscale_installed": true,
        "tailscale": true,
        "tailscale_mode": "magic_dns_ws",
        "tailscale_dns_name": "desk.tailnet.ts.net",
    });
    assert_eq!(
        tailscale_hint(&magic),
        "Phones connect via desk.tailnet.ts.net (MagicDNS WS)."
    );
    assert!(tailscale_mode_caption(&magic).contains("MagicDNS"));
    let raw_ip = json!({
        "tailscale_installed": true,
        "tailscale": true,
        "tailscale_mode": "tailscale_ip_ws",
        "tailscale_ip": "100.64.0.9",
    });
    assert_eq!(
        tailscale_hint(&raw_ip),
        "Devices on your tailnet connect to 100.64.0.9 directly."
    );
    assert!(tailscale_mode_caption(&raw_ip).contains("100.x"));
    let serve = json!({
        "tailscale_installed": true,
        "tailscale": true,
        "tailscale_mode": "serve",
        "tailscale_dns_name": "desk.tailnet.ts.net",
    });
    assert_eq!(
        tailscale_hint(&serve),
        "Phones connect via desk.tailnet.ts.net (HTTPS)."
    );
    assert!(tailscale_mode_caption(&serve).contains("Tailscale Serve"));
    // Unknown modes take the Serve wording too.
    assert!(tailscale_mode_caption(&off).contains("Tailscale Serve"));
}

#[test]
fn orchestration_view_defaults_and_malformed_fields() {
    let view = orchestration_view(&Settings::default());
    assert_eq!(view.max_active_children, 4);
    assert_eq!(view.lead_max_children, 6);
    assert_eq!(view.max_depth, 2);
    assert_eq!(view.rotation_budget, 200_000);
    assert!(!view.push);
    assert!(view.role_defaults.is_empty());

    let mut settings = Settings::default();
    settings.extra.insert(
        "orchestration".to_string(),
        json!({
            "max_active_children": 9,
            // Wrong types fall back instead of failing the read.
            "lead_max_children": "many",
            "max_depth": -1,
            "lead_autonomy": "act",
            "lead_workspace": "worktree",
            "lead_push_without_asking": true,
            "rotation_budget_tokens": 0,
            "role_defaults": {
                "reviewer": {
                    "provider": "codex",
                    "model": "gpt-x",
                    "effort": "high",
                },
                "planner": {
                    "provider": { "kind": "claude-code", "instance": "work" },
                },
                "broken": { "provider": 7, "model": 3 },
            },
        }),
    );
    let view = orchestration_view(&settings);
    assert_eq!(view.max_active_children, 9);
    assert_eq!(view.lead_max_children, 6);
    assert_eq!(view.max_depth, 2);
    assert_eq!(view.autonomy, CoordinatorAutonomy::Act);
    assert_eq!(view.workspace, CoordinatorWorkspace::Worktree);
    assert!(view.push);
    assert_eq!(view.rotation_budget, 0);
    let reviewer = &view.role_defaults["reviewer"];
    let provider = reviewer.provider.as_ref().expect("string provider");
    assert_eq!(provider.kind, "codex");
    assert_eq!(provider.instance, "");
    assert_eq!(reviewer.model.as_deref(), Some("gpt-x"));
    assert_eq!(reviewer.effort.as_deref(), Some("high"));
    let planner = &view.role_defaults["planner"];
    let provider = planner.provider.as_ref().expect("object provider");
    assert_eq!(provider.kind, "claude-code");
    assert_eq!(provider.instance, "work");
    assert_eq!(planner.model, None);
    let broken = &view.role_defaults["broken"];
    assert!(broken.provider.is_none());
    assert_eq!(broken.model, None);
}

#[test]
fn orchestration_view_clamps_instead_of_wrapping() {
    let mut settings = Settings::default();
    settings.extra.insert(
        "orchestration".to_string(),
        json!({
            // 2^32 would truncate to a cap of zero children.
            "max_active_children": 4_294_967_296_u64,
            "lead_max_children": u64::MAX,
        }),
    );
    let view = orchestration_view(&settings);
    assert_eq!(view.max_active_children, u32::MAX);
    assert_eq!(view.lead_max_children, u32::MAX);
}

#[test]
fn material_json_round_trips_and_clamps() {
    let material = VariantMaterial {
        material: MaterialKind::Solid,
        sidebar_opacity: 80,
        content_opacity: 90,
        last_content_opacity: 70,
        blur: Some(12),
        surface_opacity: Some(60),
    };
    let stored = material_json(&material);
    assert_eq!(
        material_from_json(&stored, MaterialPlatform::MacOs, MaterialVariant::Dark),
        material
    );

    // Stored values above the u8 range clamp, missing/wrong-typed
    // fields take the platform defaults, absent optionals stay off.
    let defaults = VariantMaterial::defaults(MaterialVariant::Light, MaterialPlatform::LinuxSharp);
    let read = material_from_json(
        &json!({
            "material": "bogus",
            "sidebarOpacity": 999,
            "contentOpacity": "opaque",
            "blur": 300,
        }),
        MaterialPlatform::LinuxSharp,
        MaterialVariant::Light,
    );
    assert_eq!(read.sidebar_opacity, 255);
    assert_eq!(read.content_opacity, defaults.content_opacity);
    assert_eq!(read.last_content_opacity, defaults.last_content_opacity);
    assert_eq!(read.blur, Some(255));
    assert_eq!(read.surface_opacity, None);
    // An unknown material name reads translucent, not the
    // platform default (solid on LinuxSharp).
    assert_eq!(read.material, MaterialKind::Translucent);
    assert_eq!(defaults.material, MaterialKind::Solid);
}

#[test]
fn prefs_bodies_preserve_unknown_keys() {
    let mut koko = Koko::default();
    koko.settings_page.app_extra = json!({ "other.tool": 1, "ui.zoom": 9.0 });
    let body: Json = serde_json::from_str(&koko.app_prefs_body()).expect("app body json");
    assert_eq!(body["other.tool"], json!(1));
    assert_eq!(body["ui.zoom"], json!(koko.settings_page.prefs.ui_zoom));
    assert_eq!(
        body["transcript.density"],
        json!(density_wire(koko.settings_page.prefs.transcript_density))
    );

    koko.settings_page.gpuix_extra = json!({ "unrelated": true });
    let body: Json = serde_json::from_str(&koko.gpuix_body()).expect("gpuix body json");
    assert_eq!(body["unrelated"], json!(true));
    assert_eq!(body["koko.onboarding.completed"], json!(false));

    // A non-object extra (corrupt file) is replaced, not merged.
    koko.settings_page.app_extra = json!("junk");
    let body: Json = serde_json::from_str(&koko.app_prefs_body()).expect("app body json");
    assert!(body.is_object());
    assert!(body.get("ui.zoom").is_some());

    let body: Json = serde_json::from_str(&koko.appearance_body()).expect("appearance json");
    assert_eq!(body["version"], json!(3));
    assert_eq!(
        body["theme"],
        json!(theme_wire(koko.settings_page.prefs.theme))
    );
    assert!(body["window"]["dark"].is_object());
    assert!(body["window"]["light"].is_object());

    let body: Json = serde_json::from_str(&koko.notes_home_body()).expect("notes json");
    assert_eq!(
        body["globalHome"],
        json!(notes_home_wire(koko.settings_page.prefs.global_notes_home))
    );
}

#[test]
fn prefs_apply_tolerates_partial_documents() {
    let mut koko = Koko::default();
    // Empty appearance: system theme, mica backdrops.
    koko.settings_apply_appearance(&json!({}));
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::System);
    assert_eq!(koko.settings_page.backdrop_dark, "mica");
    assert_eq!(koko.settings_page.backdrop_light, "mica");
    koko.settings_apply_appearance(&json!({
        "theme": "dark",
        "backdropDark": "acrylic",
        "window": { "dark": { "material": "solid", "sidebarOpacity": 55 } },
    }));
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::Dark);
    assert_eq!(koko.settings_page.backdrop_dark, "acrylic");
    assert_eq!(
        koko.settings_page.prefs.dark_material.material,
        MaterialKind::Solid
    );
    assert_eq!(koko.settings_page.prefs.dark_material.sidebar_opacity, 55);

    // Zoom snaps to a known step; density reads its wire name.
    koko.settings_apply_app_prefs(&json!({
        "ui.zoom": 1.13,
        "transcript.density": "minimal",
    }));
    assert!(ZOOM_STEPS.contains(&koko.settings_page.prefs.ui_zoom));
    assert_eq!(
        koko.settings_page.prefs.transcript_density,
        TranscriptDensity::Minimal
    );
    // Wrong-typed values leave the current prefs alone.
    let zoom = koko.settings_page.prefs.ui_zoom;
    koko.settings_apply_app_prefs(&json!({ "ui.zoom": "big" }));
    assert_eq!(koko.settings_page.prefs.ui_zoom, zoom);

    koko.settings_apply_gpuix(&json!({
        "koko.askBeforeClose": true,
        "koko.files.wrap": true,
        "koko.files.editor": "Code",
        "koko.onboarding.completed": true,
    }));
    assert!(koko.settings_page.prefs.ask_before_close);
    assert!(koko.settings_page.prefs.file_wrap);
    assert_eq!(
        koko.settings_page.prefs.file_editor.as_deref(),
        Some("Code")
    );
    assert!(koko.settings_page.prefs.onboarding_completed);
    // A later partial read clears the editor/onboarding markers
    // (they are read as present-or-absent, not merged).
    koko.settings_apply_gpuix(&json!({}));
    assert_eq!(koko.settings_page.prefs.file_editor, None);
    assert!(!koko.settings_page.prefs.onboarding_completed);
    assert!(koko.settings_page.prefs.ask_before_close);

    koko.settings_apply_notes_home(&json!({ "globalHome": "separate" }));
    assert_eq!(
        koko.settings_page.prefs.global_notes_home,
        GlobalNotesHome::Separate
    );
    koko.settings_apply_notes_home(&json!({}));
    assert_eq!(
        koko.settings_page.prefs.global_notes_home,
        GlobalNotesHome::Separate
    );
}

#[test]
fn validate_settings_edit_boundaries_per_path() {
    let koko = Koko::default();
    let check = |path: &str, value: Json| koko.validate_settings_edit(path, &value);
    // Ask deadline: 1 minute to 4 hours, numbers only.
    assert!(check("ask_deadlines.max_seconds", json!(59)).is_some());
    assert_eq!(check("ask_deadlines.max_seconds", json!(60)), None);
    assert_eq!(check("ask_deadlines.max_seconds", json!(14_400)), None);
    assert!(check("ask_deadlines.max_seconds", json!(14_401)).is_some());
    assert!(check("ask_deadlines.max_seconds", json!("600")).is_some());
    assert!(check("ask_deadlines.max_seconds", json!(-60)).is_some());
    assert!(check("ask_deadlines.max_seconds", json!(600.0)).is_some());
    // Orchestration counts and depth.
    for path in [
        "orchestration.max_active_children",
        "orchestration.lead_max_children",
    ] {
        assert!(check(path, json!(0)).is_some(), "{path}");
        assert_eq!(check(path, json!(1)), None, "{path}");
        assert_eq!(check(path, json!(16)), None, "{path}");
        assert!(check(path, json!(17)).is_some(), "{path}");
    }
    assert!(check("orchestration.max_depth", json!(0)).is_some());
    assert_eq!(check("orchestration.max_depth", json!(4)), None);
    assert!(check("orchestration.max_depth", json!(5)).is_some());
    // Rotation budget: 0 is off, otherwise at least 50k.
    assert_eq!(
        check("orchestration.rotation_budget_tokens", json!(0)),
        None
    );
    assert!(check("orchestration.rotation_budget_tokens", json!(49_999)).is_some());
    assert_eq!(
        check("orchestration.rotation_budget_tokens", json!(50_000)),
        None
    );
    // Background fields share the ceiling; unknown background
    // sub-paths and unrelated paths are not validated here.
    assert_eq!(check("background.session_idle_minutes", json!(0)), None);
    assert_eq!(
        check("background.daemon_idle_exit_minutes", json!(100_000)),
        None
    );
    assert!(check("background.max_idle_sessions", json!(100_001)).is_some());
    assert_eq!(check("background.something_new", json!(999_999_999)), None);
    assert_eq!(check("default_provider", json!("codex")), None);
}

#[test]
fn validate_settings_edit_rejects_u32_wraparound() {
    // Regression: the u64 -> u32 cast wrapped, so 2^32+1
    // validated as a max-children count of 1 (and 2^32 as a
    // background value of 0) and the huge value was written.
    let koko = Koko::default();
    let wrapped = u64::from(u32::MAX) + 2; // wraps to 1
    assert!(
        koko.validate_settings_edit("orchestration.max_active_children", &json!(wrapped))
            .is_some()
    );
    assert!(
        koko.validate_settings_edit("orchestration.max_depth", &json!(wrapped))
            .is_some()
    );
    assert!(
        koko.validate_settings_edit(
            "background.session_idle_minutes",
            &json!(u64::from(u32::MAX) + 1)
        )
        .is_some()
    );
}

#[test]
fn validate_settings_edit_compaction_threshold() {
    let koko = Koko::default();
    let path = "compaction.auto_compact_tokens.claude-code";
    // Null is the Default choice.
    assert_eq!(koko.validate_settings_edit(path, &Json::Null), None);
    assert_eq!(koko.validate_settings_edit(path, &json!(100_000)), None);
    assert_eq!(koko.validate_settings_edit(path, &json!(1_000_000)), None);
    assert!(koko.validate_settings_edit(path, &json!(99_999)).is_some());
    assert!(
        koko.validate_settings_edit(path, &json!(1_000_001))
            .is_some()
    );
    // A non-number is not silently Default.
    for value in [json!("200000"), json!(true), json!(-5), json!(200_000.5)] {
        assert!(
            koko.validate_settings_edit(path, &value).is_some(),
            "{value}"
        );
    }
}

#[test]
fn storage_category_prefers_categories_then_extra() {
    let stats = StorageStats {
        total_bytes: 0,
        categories: vec![
            json!({ "id": "database", "bytes": 10 }),
            json!({ "id": "database", "bytes": 99 }),
            json!({ "id": "assets", "bytes": "lots" }),
            json!({ "bytes": 7 }),
        ],
        extra: [
            ("database_bytes".to_string(), json!(1)),
            ("assets_bytes".to_string(), json!(5)),
            ("other_bytes".to_string(), json!(-3)),
        ]
        .into_iter()
        .collect(),
    };
    // First matching category wins over the extra fallback.
    assert_eq!(storage_category(&stats, "database"), 10);
    // A malformed category byte count falls through to extra.
    assert_eq!(storage_category(&stats, "assets"), 5);
    // Unknown and malformed-extra categories read as zero.
    assert_eq!(storage_category(&stats, "missing"), 0);
    assert_eq!(storage_category(&stats, "other"), 0);
}

#[test]
fn worktree_usage_line_states() {
    assert_eq!(
        worktree_usage_line(&json!({ "measuring": true, "bytes": 2048 })),
        "Measuring…"
    );
    assert_eq!(worktree_usage_line(&json!({ "bytes": 2048 })), "2.0 KB");
    assert_eq!(worktree_usage_line(&json!({ "bytes": 0 })), "0 B");
    assert_eq!(
        worktree_usage_line(&json!({ "bytes": 3072, "build_bytes": 1024 })),
        "3.0 KB · 1.0 KB build output"
    );
    // Build bytes alone do not invent a total.
    assert_eq!(
        worktree_usage_line(&json!({ "build_bytes": 1024 })),
        "Size unknown"
    );
    assert_eq!(worktree_usage_line(&json!({})), "Size unknown");
    assert_eq!(
        worktree_usage_line(&json!({ "bytes": "big" })),
        "Size unknown"
    );
}

#[test]
fn worktree_clean_line_freed_removed_and_kept() {
    assert_eq!(
        worktree_clean_line(&json!({ "freed_bytes": 2048, "removed": true })),
        "Freed 2.0 KB."
    );
    // Freed wins even when entries were kept; kept lines follow.
    let line = worktree_clean_line(&json!({
        "freed_bytes": 1024,
        "kept": [
            { "path": "a", "reason": "in use" },
            { "path": "b" },
        ],
    }));
    assert_eq!(line, "Freed 1.0 KB.\nKept a: in use.\nKept b: .");
    let removed = worktree_clean_line(&json!({ "freed_bytes": 0, "removed": true }));
    assert!(removed.contains("disk gained no space"), "{removed}");
    assert_eq!(
        worktree_clean_line(&json!({ "kept": "not-a-list" })),
        "Nothing to remove."
    );
}

#[test]
fn on_this_computer_and_pairing_expiry_copy() {
    let mut remote = ctx();
    remote.local_daemon = false;
    remote.machine_name = "fedora".to_string();
    assert_eq!(on_this_computer(&ctx()), "on this computer");
    assert_eq!(on_this_computer(&remote), "on fedora");
    remote.machine_name.clear();
    assert_eq!(on_this_computer(&remote), "on the connected computer");

    let mut ui = SettingsUi::default();
    assert_eq!(ui.pairing_expiry_hint(), "");
    ui.pairing.code = "123 456".to_string();
    assert_eq!(ui.pairing_expiry_hint(), "Use once before it expires");
    ui.pairing.expires_at = "2026-12-10T01:00:00Z".to_string();
    assert_eq!(
        ui.pairing_expiry_hint(),
        "Use once before 2026-12-10T01:00:00Z"
    );
}

#[test]
fn format_bytes_unit_boundaries() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(1023), "1023 B");
    assert_eq!(format_bytes(1024), "1.0 KB");
    assert_eq!(format_bytes(1536), "1.5 KB");
    assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
    assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 GB");
    assert_eq!(format_bytes(1024_u64.pow(4)), "1.0 TB");
    // TB is the top unit; larger sizes stay in TB.
    assert_eq!(format_bytes(1024_u64.pow(5)), "1024.0 TB");
}

#[test]
fn tab_icon_names_every_tab_and_falls_back() {
    for (id, icon) in [
        ("general", "symbol:settings"),
        ("appearance", "symbol:moon"),
        ("notifications", "symbol:notifications"),
        ("agents", "symbol:sparkles"),
        ("accounts", "symbol:people"),
        ("integrations", "symbol:link"),
        ("skills", "symbol:book"),
        ("plugins", "symbol:adjust"),
        ("projects", "symbol:document"),
        ("computer", "symbol:open-app"),
        ("machines", "symbol:globe"),
        ("devices", "symbol:smartphone"),
        ("background", "symbol:timer"),
        ("storage", "symbol:package"),
        ("about", "symbol:info"),
    ] {
        assert_eq!(tab_icon(id), icon, "{id}");
    }
    assert_eq!(tab_icon("future-tab"), "symbol:circle");
    assert_eq!(tab_icon(""), "symbol:circle");
}

#[test]
fn at_path_marks_shared_fields_and_clears_stale_marks() {
    let row = SettingsRow::new("r", "r", "Model", "select").at_path("providers.codex.model");
    assert_eq!(row.path, "providers.codex.model");
    assert_eq!(row.shared_path, "providers.codex.model");
    assert_eq!(row.action, "settingsEdit");
    assert_eq!(row.action_arg, "providers.codex.model");

    let row = SettingsRow::new("r", "r", "Background", "switch").at_path("background");
    assert_eq!(row.shared_path, "", "local field carries no shared mark");

    // Rebinding a row to a local path must drop the old shared
    // mark, or the edit would fan out to other machines.
    let row = SettingsRow::new("r", "r", "Model", "select")
        .at_path("providers.codex.model")
        .at_path("background");
    assert_eq!(row.path, "background");
    assert_eq!(row.shared_path, "");
    assert_eq!(row.action_arg, "background");

    // fires() retargets the mutation without touching the path.
    let row = SettingsRow::new("r", "r", "Reset", "button").fires("settingsReset", "all");
    assert_eq!(row.action, "settingsReset");
    assert_eq!(row.action_arg, "all");
    assert_eq!(row.path, "");
}

#[test]
fn json_accessors_default_on_missing_or_wrong_types() {
    let value = json!({"on": true, "off": false, "count": 7, "word": "yes"});
    assert!(json_bool(&value, "on"));
    assert!(!json_bool(&value, "off"));
    assert!(!json_bool(&value, "missing"));
    assert!(!json_bool(&value, "word"), "a string is not a switch");
    assert_eq!(json_switch(&value, "on"), SwitchState::On);
    assert_eq!(json_switch(&value, "missing"), SwitchState::Off);
    assert_eq!(json_u64(&value, "count"), 7);
    assert_eq!(json_u64(&value, "word"), 0);
    assert_eq!(json_u64(&json!({"count": -1}), "count"), 0);
    assert_eq!(json_u64(&json!(null), "count"), 0);
}

#[test]
fn prefs_padded_words_restore_the_chosen_values() {
    let mut koko = Koko::default();
    koko.settings_apply_appearance(&json!({
        "theme": " dark ",
        "window": {
            "dark": { "material": " solid " },
            "light": { "material": " translucent " }
        }
    }));
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::Dark);
    assert_eq!(
        koko.settings_page.prefs.dark_material.material,
        MaterialKind::Solid
    );
    assert_eq!(
        koko.settings_page.prefs.light_material.material,
        MaterialKind::Translucent
    );
    koko.settings_apply_app_prefs(&json!({ "transcript.density": " minimal " }));
    assert_eq!(
        koko.settings_page.prefs.transcript_density,
        TranscriptDensity::Minimal
    );
    koko.settings_apply_notes_home(&json!({ "globalHome": " separate " }));
    assert_eq!(
        koko.settings_page.prefs.global_notes_home,
        GlobalNotesHome::Separate
    );
}
