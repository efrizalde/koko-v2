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
