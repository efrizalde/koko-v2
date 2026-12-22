use koko_protocol::composer::PermissionMode;
use koko_protocol::settings::Settings;
use serde_json::json;

use super::*;

#[test]
fn catalog_has_fifteen_tabs_and_accounts_action() {
    assert_eq!(SETTINGS_TABS.len(), 15);
    assert_eq!(SettingsTab::Accounts.info().subtitle, None);
    assert_eq!(SettingsTab::Accounts.header_action(), Some("Add account"));
    assert_eq!(SettingsTab::from_id("devices"), Some(SettingsTab::Devices));
}

#[test]
fn search_ranks_and_enter_picks_first() {
    assert_eq!(search_settings("").len(), 15);
    assert_eq!(
        search_enter_pick("appearance"),
        Some(SettingsTab::Appearance)
    );
    assert_eq!(search_enter_pick("pairing"), Some(SettingsTab::Devices));
    assert_eq!(search_enter_pick("worktree"), Some(SettingsTab::General));
    assert_eq!(search_settings("zzzz"), Vec::<SettingsTab>::new());
    assert_eq!(
        no_match_text("zzzz"),
        "No settings match \u{201c}zzzz\u{201d}."
    );
}

#[test]
fn store_optimistic_write_cycle() {
    let mut store = SettingsStore::new(Settings::default());
    let first = store
        .set_notifications(SwitchState::Off)
        .expect("first write");
    assert!(!first.settings.typed().notifications);
    assert!(first.base.expect("base").typed().notifications);
    assert!(store.write_in_flight());
    // A second edit queues behind the flight.
    assert!(store.set_worktrees_default(SwitchState::On).is_none());
    let saved = Settings {
        notifications: false,
        ..Settings::default()
    };
    let next = store.write_succeeded(saved).expect("queued write");
    assert!(next.settings.typed().worktrees_default);
    assert!(!next.base.expect("base").typed().notifications);
    // Failure reverts to confirmed and toasts once.
    store.write_failed();
    assert!(!store.current().worktrees_default);
    assert_eq!(
        store.take_toast().map(|toast| toast.0),
        Some(SAVE_FAILED_TOAST)
    );
    assert!(store.take_toast().is_none());
}

#[test]
fn store_patch_and_changed() {
    let mut store = SettingsStore::new(Settings::default());
    let write = store
        .apply_patch("background.session_idle_minutes", json!(25))
        .expect("patch")
        .expect("write");
    assert_eq!(write.settings.typed().background.session_idle_minutes, 25);
    let remote = Settings {
        generate_titles: false,
        ..Settings::default()
    };
    store.settings_changed(remote);
    // Mid-flight: optimistic edit survives, base moved.
    assert_eq!(store.current().background.session_idle_minutes, 25);
    assert!(!store.confirmed().generate_titles);
    assert!(store.apply_patch("bad..path", json!(1)).is_err());
}

#[test]
fn local_prefs_materials_and_zoom() {
    let mut variant = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::MacOs);
    assert_eq!(variant.sidebar_opacity, 90);
    assert_eq!(variant.blur, Some(64));
    assert!(variant.sidebar_only());
    variant.set_sidebar_only(TranslucencyScope::WholeWindow);
    assert_eq!(variant.content_opacity, 85);
    variant.set_sidebar_only(TranslucencyScope::SidebarOnly);
    assert_eq!(variant.last_content_opacity, 85);
    assert!(
        variant
            .summary(MaterialVariant::Dark, MaterialPlatform::MacOs)
            .contains("Sidebar 90%")
    );
    let sharp = VariantMaterial::defaults(MaterialVariant::Light, MaterialPlatform::LinuxSharp);
    assert_eq!(sharp.material, MaterialKind::Solid);
    assert_eq!(sharp.sidebar_opacity, 97);
    assert_eq!(zoom_label(1.25), "125%");
    assert_eq!(nearest_zoom_index(1.2), 4);
    assert_eq!(max_fitting_zoom(1200.0, 800.0), 1.5);
    let mut prefs = LocalPrefs::defaults(MaterialPlatform::MacOs);
    prefs.dark_material.sidebar_opacity = 61;
    prefs.light_material.sidebar_opacity = 62;
    assert_eq!(prefs.active_material(SystemTheme::Dark).sidebar_opacity, 61);
    assert_eq!(
        prefs.active_material(SystemTheme::Light).sidebar_opacity,
        62
    );
    prefs.theme = ThemePreference::Light;
    assert_eq!(prefs.active_material(SystemTheme::Dark).sidebar_opacity, 62);
    prefs.set_zoom(1.3);
    assert_eq!(prefs.ui_zoom, 1.25);
    assert!(prefs.show_actual_size());
}

#[test]
fn density_and_validation_copy() {
    assert!(
        TranscriptDensity::All
            .description()
            .ends_with(DENSITY_SUFFIX)
    );
    assert_eq!(
        validate_compaction_threshold(Some(50_000)),
        Err(COMPACTION_THRESHOLD_ERROR)
    );
    assert!(validate_compaction_threshold(None).is_ok());
    assert!(validate_ask_deadline_max(900));
    assert!(!validate_ask_deadline_max(30));
    assert!(validate_rotation_budget(0));
    assert!(!validate_rotation_budget(10_000));
    assert_eq!(
        permission_mode_hint(PermissionMode::Auto),
        "Ask only for actions that look unsafe"
    );
}

#[test]
fn mixed_detection_and_shared_fields() {
    assert!(is_shared_field("providers.codex.model"));
    assert!(!is_shared_field("background"));
    let field = NetworkField {
        path: "notifications".to_string(),
        values: vec![
            NetworkFieldValue {
                machine_id: "a".to_string(),
                machine_name: "Desk".to_string(),
                is_self: true,
                value: Some(json!(true)),
            },
            NetworkFieldValue {
                machine_id: "b".to_string(),
                machine_name: "Laptop".to_string(),
                is_self: false,
                value: Some(json!(false)),
            },
        ],
        pending_machines: vec!["Server".to_string()],
    };
    assert!(is_mixed(&field));
    let mark = mixed_mark(&field).expect("mark");
    assert_eq!(mark.waiting_line.as_deref(), Some("Waiting for Server"));
    let items = mixed_use_items(&field);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].label, "Use On on all machines");
}

#[test]
fn describe_field_value_by_path() {
    assert_eq!(describe_field_value("notifications", None), "Not set");
    assert_eq!(
        describe_field_value("notifications", Some(&json!(true))),
        "On"
    );
    assert_eq!(
        describe_field_value("notifications", Some(&json!(false))),
        "Off"
    );
    assert_eq!(
        describe_field_value("title_provider", Some(&json!("codex"))),
        "codex"
    );
    assert_eq!(
        describe_field_value("ask_deadlines", Some(&json!(900))),
        "900"
    );
    assert_eq!(
        describe_field_value("orchestration", Some(&json!(null))),
        "null"
    );
    // Permission modes and older thresholds get their picker labels.
    for (raw, label) in [
        ("supervised", "Supervised"),
        ("accept-edits", "Accept edits"),
        ("auto", "Auto"),
        ("full-access", "Full access"),
        // A mode this client predates reads as supervised.
        ("yolo", "Supervised"),
    ] {
        assert_eq!(
            describe_field_value("default_permission_mode", Some(&json!(raw))),
            label
        );
    }
    for (raw, label) in [
        ("never", "Never"),
        ("three_days", "3 days"),
        ("seven_days", "7 days"),
        ("thirty_days", "30 days"),
        ("fortnight", "7 days"),
    ] {
        assert_eq!(
            describe_field_value("older_after", Some(&json!(raw))),
            label
        );
    }
    // Padded/cased stored values still get their picker
    // label — " Full-Access " must not read as Supervised.
    assert_eq!(
        describe_field_value(" default_permission_mode ", Some(&json!(" Full-Access "))),
        "Full access"
    );
    assert_eq!(
        describe_field_value("older_after", Some(&json!("THIRTY_DAYS"))),
        "30 days"
    );
    // Non-string values on typed paths fall back to raw JSON.
    assert_eq!(
        describe_field_value("default_permission_mode", Some(&json!(3))),
        "3"
    );
    assert_eq!(
        describe_field_value("older_after", Some(&json!(true))),
        "true"
    );
}

#[test]
fn permission_and_older_labels_cover_every_variant() {
    assert_eq!(permission_mode_name(PermissionMode::Unknown), "Supervised");
    assert_eq!(
        permission_mode_name(PermissionMode::FullAccess),
        "Full access"
    );
    assert_eq!(
        permission_mode_hint(PermissionMode::Unknown),
        permission_mode_hint(PermissionMode::Supervised)
    );
    let labels: Vec<&str> = OLDER_CHOICES
        .iter()
        .map(|c| older_after_label(*c))
        .collect();
    assert_eq!(labels, ["Never", "3 days", "7 days", "30 days"]);
    assert_eq!(
        older_after_label(koko_protocol::settings::OlderAfter::Unknown),
        "7 days"
    );
}

#[test]
fn background_fields_read_write_without_clobbering() {
    use koko_protocol::settings::BackgroundSettings;

    let mut background = BackgroundSettings::default();
    let before = background.clone();
    for (index, field) in BackgroundField::ALL.iter().enumerate() {
        let value = 10 + u32::try_from(index).unwrap();
        field.set(&mut background, value);
        assert_eq!(field.value(&background), value);
    }
    // Every field moved exactly its own slot.
    assert_ne!(background, before);
    assert_eq!(background.session_idle_minutes, 10);
    assert_eq!(background.max_idle_sessions, 11);
    assert_eq!(background.terminal_idle_minutes, 12);
    assert_eq!(background.daemon_idle_exit_minutes, 13);

    assert_eq!(BackgroundField::MaxIdleSessions.unit(), "sessions");
    assert_eq!(BackgroundField::MaxIdleSessions.step(), 1);
    assert_eq!(BackgroundField::SessionIdle.unit(), "minutes");
    assert_eq!(BackgroundField::SessionIdle.step(), 5);
    assert_eq!(BackgroundField::SessionIdle.value_label(0), "Off");
    assert_eq!(BackgroundField::MaxIdleSessions.value_label(0), "Off");
    assert_eq!(BackgroundField::SessionIdle.value_label(25), "25 minutes");
    assert_eq!(
        BackgroundField::MaxIdleSessions.value_label(3),
        "3 sessions"
    );
    let labels: Vec<&str> = BackgroundField::ALL.iter().map(|f| f.label()).collect();
    assert_eq!(
        labels,
        [
            "Release idle sessions after",
            "Idle sessions to keep",
            "Close idle terminals after",
            "Exit when idle after",
        ]
    );
    for field in BackgroundField::ALL {
        assert!(validate_background_value(field, 0));
        assert!(validate_background_value(field, 100_000));
        assert!(!validate_background_value(field, 100_001));
    }
}

#[test]
fn coordinator_enums_wire_round_trip() {
    for autonomy in [
        CoordinatorAutonomy::Act,
        CoordinatorAutonomy::ProposeLarge,
        CoordinatorAutonomy::ProposeAll,
    ] {
        assert_eq!(
            CoordinatorAutonomy::from_wire(autonomy.wire()),
            Some(autonomy)
        );
        assert!(!autonomy.label().is_empty() && !autonomy.hint().is_empty());
    }
    assert_eq!(
        CoordinatorAutonomy::default(),
        CoordinatorAutonomy::ProposeLarge
    );
    assert_eq!(CoordinatorAutonomy::from_wire("propose_all"), None);
    assert_eq!(CoordinatorAutonomy::from_wire("ACT"), None);
    assert_eq!(CoordinatorAutonomy::from_wire(""), None);
    // Padded wire values still parse.
    assert_eq!(
        CoordinatorAutonomy::from_wire(" propose_first "),
        Some(CoordinatorAutonomy::ProposeAll)
    );

    for workspace in [CoordinatorWorkspace::Shared, CoordinatorWorkspace::Worktree] {
        assert_eq!(
            CoordinatorWorkspace::from_wire(workspace.wire()),
            Some(workspace)
        );
        assert_ne!(workspace.label(), "");
    }
    assert_eq!(
        CoordinatorWorkspace::default(),
        CoordinatorWorkspace::Shared
    );
    assert_eq!(CoordinatorWorkspace::from_wire("clone"), None);
    assert_eq!(
        CoordinatorWorkspace::from_wire(" worktree "),
        Some(CoordinatorWorkspace::Worktree)
    );
}

#[test]
fn numeric_validators_and_rotation_labels() {
    assert_eq!(rotation_budget_label(0), "Off");
    assert_eq!(rotation_budget_label(100_000), "100k");
    assert_eq!(rotation_budget_label(1_000), "1k");
    assert_eq!(rotation_budget_label(1_500), "1500");
    assert_eq!(rotation_budget_label(999), "999");
    // The "Use default" sentinel must never render as a count.
    assert_eq!(rotation_budget_label(u64::MAX), "Use default");
    for (tokens, label) in ROTATION_BUDGET_CHOICES {
        assert_eq!(rotation_budget_label(tokens), label);
    }
    assert!(validate_rotation_budget(50_000));
    assert!(!validate_rotation_budget(49_999));
    assert!(validate_max_children(1) && validate_max_children(16));
    assert!(!validate_max_children(0) && !validate_max_children(17));
    assert!(validate_delegation_depth(1) && validate_delegation_depth(4));
    assert!(!validate_delegation_depth(0) && !validate_delegation_depth(5));
    assert!(validate_ask_deadline_max(60) && validate_ask_deadline_max(14_400));
    assert!(!validate_ask_deadline_max(59) && !validate_ask_deadline_max(14_401));
    assert!(validate_compaction_threshold(Some(100_000)).is_ok());
    assert!(validate_compaction_threshold(Some(1_000_000)).is_ok());
    assert!(validate_compaction_threshold(Some(99_999)).is_err());
    assert!(validate_compaction_threshold(Some(1_000_001)).is_err());
    for (seconds, _) in ASK_DEADLINE_CHOICES {
        assert!(validate_ask_deadline_max(seconds));
    }
}

#[test]
fn orchestration_patch_wraps_fields() {
    let fields = std::collections::BTreeMap::from([
        ("lead_autonomy".to_string(), json!("act")),
        ("lead_max_children".to_string(), json!(4)),
    ]);
    assert_eq!(
        orchestration_patch(&fields),
        json!({"orchestration": {"lead_autonomy": "act", "lead_max_children": 4}})
    );
    assert_eq!(
        orchestration_patch(&std::collections::BTreeMap::new()),
        json!({"orchestration": {}})
    );
}

#[test]
fn theme_and_material_platform_matrix() {
    assert!(ThemePreference::System.is_dark(SystemTheme::Dark));
    assert!(!ThemePreference::System.is_dark(SystemTheme::Light));
    assert!(!ThemePreference::Light.is_dark(SystemTheme::Dark));
    assert!(ThemePreference::Dark.is_dark(SystemTheme::Light));
    assert_eq!(ThemePreference::System.onboarding_label(), "Match system");
    assert_eq!(ThemePreference::Dark.onboarding_label(), "Dark");
    assert_eq!(ThemePreference::default(), ThemePreference::System);

    for platform in [
        MaterialPlatform::MacOs,
        MaterialPlatform::Windows,
        MaterialPlatform::LinuxBlur,
        MaterialPlatform::LinuxSharp,
    ] {
        assert!(platform.supports_translucency());
        assert_eq!(WindowChoice::offered(platform).len(), 3);
    }
    assert!(!MaterialPlatform::None.supports_translucency());
    assert_eq!(WindowChoice::offered(MaterialPlatform::None), Vec::new());
    assert_eq!(MaterialPlatform::Windows.backdrop_label(), Some("Mica"));
    assert_eq!(MaterialPlatform::LinuxBlur.backdrop_label(), Some("Blur"));
    assert_eq!(MaterialPlatform::LinuxSharp.backdrop_label(), None);
    assert_eq!(MaterialPlatform::None.backdrop_label(), None);

    let windows = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::Windows);
    assert_eq!(windows.material, MaterialKind::Translucent);
    assert_eq!(windows.blur, None);
    let none = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::None);
    assert_eq!(none.material, MaterialKind::Solid);
    assert_eq!(none.sidebar_opacity, 90);
}

#[test]
fn effective_surface_opacity_precedence() {
    let mut material = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::MacOs);
    assert_eq!(
        material.effective_surface_opacity(MaterialVariant::Dark, MaterialPlatform::MacOs),
        55
    );
    assert_eq!(
        material.effective_surface_opacity(MaterialVariant::Light, MaterialPlatform::MacOs),
        70
    );
    // Sharp Linux outranks the variant default...
    assert_eq!(
        material.effective_surface_opacity(MaterialVariant::Dark, MaterialPlatform::LinuxSharp),
        95
    );
    // ...but an explicit value outranks both.
    material.surface_opacity = Some(42);
    assert_eq!(
        material.effective_surface_opacity(MaterialVariant::Dark, MaterialPlatform::LinuxSharp),
        42
    );
}

#[test]
fn window_choice_apply_and_reset_advanced() {
    let mut material = VariantMaterial::defaults(MaterialVariant::Light, MaterialPlatform::MacOs);
    material.sidebar_opacity = 33;
    WindowChoice::Solid.apply(
        &mut material,
        MaterialVariant::Light,
        MaterialPlatform::MacOs,
    );
    assert_eq!(material.material, MaterialKind::Solid);
    // Solid only flips the kind; slider values stay for later.
    assert_eq!(material.sidebar_opacity, 33);

    WindowChoice::FullTranslucency.apply(
        &mut material,
        MaterialVariant::Light,
        MaterialPlatform::Windows,
    );
    assert_eq!(material.material, MaterialKind::Translucent);
    assert_eq!(material.content_opacity, 85);
    assert_eq!(material.surface_opacity, Some(60));
    assert!(!material.sidebar_only());
    // Windows has no blur slider to set.
    assert_eq!(material.blur, Some(64));

    material.reset_advanced(MaterialVariant::Light, MaterialPlatform::MacOs);
    assert_eq!(material.sidebar_opacity, 90);
    assert_eq!(material.content_opacity, 100);
    assert_eq!(material.surface_opacity, None);
    // Reset touches sliders only, not the chosen kind.
    assert_eq!(material.material, MaterialKind::Translucent);
    assert!(material.sidebar_only());

    // Windows defaults carry no blur value, so the summary is
    // the backdrop label alone.
    let windows = VariantMaterial::defaults(MaterialVariant::Light, MaterialPlatform::Windows);
    let summary = windows.summary(MaterialVariant::Light, MaterialPlatform::Windows);
    assert!(summary.ends_with("\u{b7} Mica"), "{summary}");
    assert!(!summary.contains("Mica 64"), "{summary}");
    let sharp = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::LinuxSharp);
    let summary = sharp.summary(MaterialVariant::Dark, MaterialPlatform::LinuxSharp);
    assert_eq!(
        summary,
        "Sidebar 97% \u{b7} Content 100% \u{b7} Surface 95%"
    );
}

#[test]
fn zoom_steps_boundaries() {
    assert_eq!(zoom_label(0.8), "80%");
    assert_eq!(zoom_label(2.0), "200%");
    assert_eq!(nearest_zoom_index(0.5), 0);
    assert_eq!(nearest_zoom_index(3.0), 7);
    assert_eq!(nearest_zoom_index(1.0), 2);
    // Exact fit counts as fitting.
    assert!(zoom_step_fits(1.5, 1200.0, 800.0));
    assert!(!zoom_step_fits(1.75, 1200.0, 800.0));
    assert_eq!(max_fitting_zoom(1200.0, 800.0), 1.5);
    // Nothing fits: the smallest step is still the answer.
    assert_eq!(max_fitting_zoom(100.0, 800.0), ZOOM_STEPS[0]);
    assert_eq!(max_fitting_zoom(10_000.0, 800.0), 2.0);

    let mut prefs = LocalPrefs::defaults(MaterialPlatform::Windows);
    assert_eq!(prefs.ui_zoom, 1.0);
    assert!(!prefs.show_actual_size());
    prefs.set_zoom(0.5);
    assert_eq!(prefs.ui_zoom, 0.8);
    assert!(prefs.show_actual_size());
    prefs.set_zoom(1.0);
    assert!(!prefs.show_actual_size());
}

#[test]
fn density_and_notes_home_copy() {
    let labels: Vec<&str> = TranscriptDensity::ALL.iter().map(|d| d.label()).collect();
    assert_eq!(labels, ["All", "Hide successful", "Hide all", "Minimal"]);
    for density in TranscriptDensity::ALL {
        assert!(density.description().ends_with(DENSITY_SUFFIX));
    }
    assert_eq!(TranscriptDensity::default(), TranscriptDensity::All);
    assert_eq!(GlobalNotesHome::Shared.label(), "Shared");
    assert_eq!(GlobalNotesHome::Separate.label(), "Separate");
    assert_eq!(GlobalNotesHome::default(), GlobalNotesHome::Shared);
    for choice in [
        WindowChoice::Solid,
        WindowChoice::TranslucentSidebar,
        WindowChoice::FullTranslucency,
    ] {
        assert!(!choice.label().is_empty() && !choice.caption().is_empty());
    }
}

#[test]
fn zoom_non_finite_input_falls_back_to_actual_size() {
    // A corrupt persisted zoom must not snap to the largest step.
    assert_eq!(nearest_zoom_index(f64::NAN), 2);
    let mut prefs = LocalPrefs::defaults(MaterialPlatform::MacOs);
    prefs.set_zoom(f64::NAN);
    assert_eq!(prefs.ui_zoom, 1.0);
    prefs.set_zoom(f64::INFINITY);
    assert_eq!(prefs.ui_zoom, 2.0);
    prefs.set_zoom(f64::NEG_INFINITY);
    assert_eq!(prefs.ui_zoom, 0.8);
    // Non-finite display geometry fits nothing, so the smallest
    // step is the ceiling rather than a NaN comparison leaking.
    assert!(!zoom_step_fits(1.0, f64::NAN, 800.0));
    assert_eq!(max_fitting_zoom(f64::NAN, 800.0), ZOOM_STEPS[0]);
    assert_eq!(max_fitting_zoom(1200.0, f64::NAN), ZOOM_STEPS[0]);
}

#[test]
fn sidebar_only_remembers_and_clamps_content_opacity() {
    let mut material = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::MacOs);
    material.content_opacity = 72;
    material.set_sidebar_only(TranslucencyScope::SidebarOnly);
    assert!(material.sidebar_only());
    assert_eq!(material.last_content_opacity, 72);
    // Re-applying sidebar-only keeps the remembered value.
    material.set_sidebar_only(TranslucencyScope::SidebarOnly);
    assert_eq!(material.last_content_opacity, 72);
    material.set_sidebar_only(TranslucencyScope::WholeWindow);
    assert_eq!(material.content_opacity, 72);
    assert!(!material.sidebar_only());
    // A remembered 100 would re-enter sidebar-only silently;
    // leaving clamps below it.
    material.last_content_opacity = 100;
    material.content_opacity = 100;
    material.set_sidebar_only(TranslucencyScope::WholeWindow);
    assert_eq!(material.content_opacity, 99);
}

#[test]
fn material_defaults_and_surface_opacity_by_platform() {
    let mac = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::MacOs);
    assert_eq!(mac.material, MaterialKind::Translucent);
    assert_eq!(mac.blur, Some(64));
    assert_eq!(
        mac.effective_surface_opacity(MaterialVariant::Dark, MaterialPlatform::MacOs),
        55
    );
    assert_eq!(
        mac.effective_surface_opacity(MaterialVariant::Light, MaterialPlatform::MacOs),
        70
    );
    let sharp = VariantMaterial::defaults(MaterialVariant::Light, MaterialPlatform::LinuxSharp);
    assert_eq!(sharp.material, MaterialKind::Solid);
    assert_eq!(sharp.sidebar_opacity, 97);
    assert_eq!(sharp.blur, None);
    assert_eq!(
        sharp.effective_surface_opacity(MaterialVariant::Light, MaterialPlatform::LinuxSharp),
        95
    );
    let none = VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::None);
    assert_eq!(none.material, MaterialKind::Solid);
    assert!(!none.sidebar_only(), "solid is never sidebar-only");
    // Explicit surface opacity wins over every default.
    let mut explicit = mac;
    explicit.surface_opacity = Some(42);
    assert_eq!(
        explicit.effective_surface_opacity(MaterialVariant::Dark, MaterialPlatform::LinuxSharp),
        42
    );
}

#[test]
fn store_provider_and_mcp_setters_are_idempotent() {
    let mut store = SettingsStore::new(Settings::default());
    assert!(
        store
            .set_provider_disabled("codex", ProviderAccess::Disabled)
            .is_some()
    );
    assert_eq!(store.current().disabled_providers, vec!["codex"]);
    // Re-disabling while a write flies queues, never duplicates.
    assert!(
        store
            .set_provider_disabled("codex", ProviderAccess::Disabled)
            .is_none()
    );
    assert_eq!(store.current().disabled_providers, vec!["codex"]);
    let saved = store.current().clone();
    assert!(store.write_succeeded(saved).is_some());
    assert!(
        store
            .set_provider_disabled("codex", ProviderAccess::Enabled)
            .is_none()
    );
    assert_eq!(store.current().disabled_providers.len(), 0);

    let mut store = SettingsStore::new(Settings::default());
    assert!(
        store
            .set_coordinator_mcp("codex", "github", McpAccess::Allowed)
            .is_some()
    );
    assert!(
        store
            .set_coordinator_mcp("codex", "github", McpAccess::Allowed)
            .is_none()
    );
    assert_eq!(
        store.current().coordinator_mcp_servers["codex"],
        vec!["github"]
    );
    let saved = store.current().clone();
    assert!(store.write_succeeded(saved).is_some());
    assert!(
        store
            .set_coordinator_mcp("codex", "github", McpAccess::Denied)
            .is_none()
    );
    assert_eq!(store.current().coordinator_mcp_servers["codex"].len(), 0);
}

#[test]
fn store_read_problem_clears_on_success_and_remote_change() {
    let mut store = SettingsStore::new(Settings::default());
    store.read_failed("could not load");
    assert_eq!(store.read_problem(), Some("could not load"));
    store.settings_changed(Settings::default());
    assert_eq!(store.read_problem(), None);

    store.read_failed("again");
    assert!(store.set_notifications(SwitchState::Off).is_some());
    assert!(!store.current().notifications);
    let saved = store.current().clone();
    assert!(store.write_succeeded(saved).is_none());
    assert_eq!(store.read_problem(), None);
    assert!(!store.confirmed().notifications);
}

#[test]
fn settings_value_at_reads_nested_paths_only() {
    let mut settings = Settings::default();
    settings
        .coordinator_mcp_servers
        .insert("codex".to_string(), vec!["github".to_string()]);
    assert_eq!(
        settings_value_at(&settings, "notifications"),
        Some(json!(true))
    );
    assert_eq!(
        settings_value_at(&settings, "coordinator_mcp_servers.codex"),
        Some(json!(["github"]))
    );
    assert_eq!(
        settings_value_at(&settings, "coordinator_mcp_servers.pi"),
        None
    );
    assert_eq!(settings_value_at(&settings, "notifications.deeper"), None);
    assert_eq!(settings_value_at(&settings, ""), None);
    assert_eq!(settings_value_at(&settings, ".notifications"), None);
}

#[test]
fn search_multi_token_case_and_ranking() {
    // Whitespace-only behaves like the empty query: the whole
    // catalog in rail order.
    assert_eq!(search_settings("   "), search_settings(""));
    assert_eq!(search_settings("")[0], SettingsTab::General);
    // Case and surrounding whitespace fold away.
    assert_eq!(
        search_enter_pick("  APPEARANCE "),
        Some(SettingsTab::Appearance)
    );
    // Every token must match somewhere (AND, not OR): one
    // unmatched word empties the result.
    assert_eq!(
        search_enter_pick("paired devices"),
        Some(SettingsTab::Devices)
    );
    assert_eq!(search_settings("devices zzzz"), Vec::<SettingsTab>::new());
    assert_eq!(search_enter_pick("devices zzzz"), None);
    // An exact title outranks tabs that only mention the word
    // in keywords or subtitles.
    let hits = search_settings("notifications");
    assert_eq!(hits.first(), Some(&SettingsTab::Notifications));
    // A group word matches its whole group, ranked below a
    // title hit for the same query.
    let hits = search_settings("system");
    assert!(hits.contains(&SettingsTab::Machines), "{hits:?}");
    assert!(hits.contains(&SettingsTab::Devices), "{hits:?}");
    // no_match_text trims the echoed query.
    assert_eq!(
        no_match_text("  zzzz  "),
        "No settings match \u{201c}zzzz\u{201d}."
    );
    // Unknown ids resolve to nothing; known ids round-trip.
    assert_eq!(SettingsTab::from_id("nope"), None);
    assert_eq!(SettingsTab::from_id(""), None);
    // A persisted id may carry padding; blank names no tab.
    assert_eq!(
        SettingsTab::from_id(" devices "),
        Some(SettingsTab::Devices)
    );
    assert_eq!(SettingsTab::from_id("  "), None);
    for info in SETTINGS_TABS {
        assert_eq!(SettingsTab::from_id(info.id), Some(info.tab));
    }
}

#[test]
fn mixed_ignores_number_form_and_key_order() {
    let entry = |name: &str, value: Option<serde_json::Value>| NetworkFieldValue {
        machine_id: name.to_string(),
        machine_name: name.to_string(),
        is_self: false,
        value,
    };
    // 1 vs 1.0 and reordered object keys are agreement, not
    // a Mixed field; the menu offers one item for both.
    let field = NetworkField {
        path: "ask_deadlines".to_string(),
        values: vec![
            entry("Desk", Some(json!({"cap": 900, "on": true}))),
            entry("Laptop", Some(json!({"on": true, "cap": 900.0}))),
        ],
        pending_machines: Vec::new(),
    };
    assert!(!is_mixed(&field));
    assert!(mixed_mark(&field).is_none());
    let items = mixed_use_items(&field);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].machines, vec!["Desk", "Laptop"]);
    // Unset against an explicit null still disagrees: one
    // machine never wrote the field, the other wrote null.
    let field = NetworkField {
        values: vec![entry("Desk", None), entry("Laptop", Some(json!(null)))],
        ..field
    };
    assert!(is_mixed(&field));
    assert_eq!(mixed_use_items(&field).len(), 2);
    // No values at all cannot disagree.
    let empty = NetworkField {
        path: "notifications".to_string(),
        values: Vec::new(),
        pending_machines: vec!["Desk".to_string()],
    };
    assert!(!is_mixed(&empty));
    assert!(mixed_mark(&empty).is_none());
}

#[test]
fn background_value_label_singular_units() {
    assert_eq!(BackgroundField::SessionIdle.value_label(1), "1 minute");
    assert_eq!(BackgroundField::MaxIdleSessions.value_label(1), "1 session");
    assert_eq!(BackgroundField::TerminalIdle.value_label(2), "2 minutes");
    assert_eq!(BackgroundField::DaemonIdleExit.value_label(1), "1 minute");
}

#[test]
fn store_apply_patch_through_scalar_fails_without_mutating() {
    let mut store = SettingsStore::new(Settings::default());
    let before = store.current().clone();
    let revision = store.revision();
    // `notifications` is a bool; patching beneath it cannot
    // land and must not clobber the document or queue a write.
    assert!(
        store
            .apply_patch("notifications.deeper", json!(true))
            .is_err()
    );
    assert!(store.apply_patch("", json!(true)).is_err());
    assert!(store.apply_patch("a..b", json!(true)).is_err());
    assert_eq!(store.current(), &before);
    assert_eq!(store.revision(), revision);
    assert!(!store.write_in_flight());
    // An unknown nested path lands in preserved extras.
    assert!(
        store
            .apply_patch("future.nested.flag", json!(true))
            .expect("patch")
            .is_some()
    );
    assert_eq!(
        settings_value_at(store.current(), "future.nested.flag"),
        Some(json!(true))
    );
}

#[test]
fn store_remote_change_mid_flight_survives_write_failure() {
    let mut store = SettingsStore::new(Settings::default());
    assert!(store.set_notifications(SwitchState::Off).is_some());
    // Another client moves the document while our write flies:
    // confirmed base moves, optimistic current does not.
    let mut remote = Settings::default();
    remote.worktrees_default = !remote.worktrees_default;
    let remote_worktrees = remote.worktrees_default;
    store.settings_changed(remote);
    assert!(!store.current().notifications);
    assert_eq!(store.confirmed().worktrees_default, remote_worktrees);
    // Our write then fails: revert to the *remote* document,
    // not the stale pre-flight one, and toast once.
    store.write_failed();
    assert!(store.current().notifications);
    assert_eq!(store.current().worktrees_default, remote_worktrees);
    assert!(store.take_toast().is_some());
    assert!(store.take_toast().is_none());
}

#[test]
fn switch_state_resolves_to_its_boolean() {
    assert!(SwitchState::On.is_on());
    assert!(!SwitchState::Off.is_on());
    assert_ne!(SwitchState::On, SwitchState::Off);
}

#[test]
fn corrupt_zoom_and_opacity_values_stay_in_range() {
    assert_eq!(zoom_label(f64::NAN), "100%");
    assert_eq!(zoom_label(f64::INFINITY), "200%");
    assert_eq!(zoom_label(-1.0), "80%");
    assert_eq!(zoom_label(0.0), "80%");
    let prefs = LocalPrefs {
        ui_zoom: f64::NAN,
        ..LocalPrefs::default()
    };
    assert!(prefs.show_actual_size());
    assert!(!LocalPrefs::default().show_actual_size());
    // Corrupt dimensions fit nothing, so the fallback is the
    // smallest step rather than the largest.
    assert_eq!(max_fitting_zoom(1200.0, -800.0), ZOOM_STEPS[0]);
    assert_eq!(max_fitting_zoom(-1200.0, 800.0), ZOOM_STEPS[0]);
    assert!(!zoom_step_fits(1.0, f64::INFINITY, 800.0));
    let material = VariantMaterial {
        sidebar_opacity: 255,
        content_opacity: 200,
        surface_opacity: Some(250),
        ..VariantMaterial::defaults(MaterialVariant::Dark, MaterialPlatform::MacOs)
    };
    assert_eq!(
        material.effective_surface_opacity(MaterialVariant::Dark, MaterialPlatform::MacOs),
        100
    );
    assert!(
        material
            .summary(MaterialVariant::Dark, MaterialPlatform::MacOs)
            .starts_with("Sidebar 100% \u{b7} Content 100% \u{b7} Surface 100%")
    );
}

#[test]
fn store_blank_kinds_servers_and_path_segments_name_nothing() {
    let mut store = SettingsStore::new(Settings::default());
    // Blank provider/MCP names write nothing and queue no
    // save; padded names store trimmed and match trimmed.
    assert!(
        store
            .set_provider_disabled("  ", ProviderAccess::Disabled)
            .is_none()
    );
    assert_eq!(store.current().disabled_providers.len(), 0);
    assert!(
        store
            .set_coordinator_mcp("codex", " ", McpAccess::Allowed)
            .is_none()
    );
    assert!(
        store
            .set_coordinator_mcp(" ", "github", McpAccess::Allowed)
            .is_none()
    );
    assert_eq!(store.current().coordinator_mcp_servers.len(), 0);
    assert!(
        store
            .set_provider_disabled(" codex ", ProviderAccess::Disabled)
            .is_some()
    );
    assert_eq!(store.current().disabled_providers, vec!["codex"]);
    // Blank path segments name no field, read or write.
    assert!(store.apply_patch("future. .flag", json!(true)).is_err());
    assert_eq!(settings_value_at(store.current(), "future. .flag"), None);
    assert!(!is_shared_field("providers. .model"));
    assert!(is_shared_field("providers.codex.model"));
    // Padding around a segment is not part of the key,
    // read, write, or shared-field classification.
    assert!(
        store
            .apply_patch(" future . nested . flag ", json!(true))
            .is_ok()
    );
    assert_eq!(
        settings_value_at(store.current(), "future.nested.flag"),
        Some(json!(true))
    );
    assert_eq!(
        settings_value_at(store.current(), " future . nested . flag "),
        Some(json!(true))
    );
    assert!(is_shared_field(" providers . codex . model "));
    assert!(is_shared_field(" notifications "));
}
