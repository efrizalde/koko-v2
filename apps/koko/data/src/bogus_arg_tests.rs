//! Bogus switch/enum-arg tests: a missing or non-bool switch
//! arg used to read as off (and NaN as on), and an unknown
//! enum wire value used to reset the chosen value to the
//! parser's default — persisting or sending a change the
//! user never made. Every arm below must act on nothing.

use super::*;

fn onboarding(koko: &mut Koko, source: &str, args: &[Value]) {
    koko.onboarding_mutation(&mut Store::default(), source, args)
        .unwrap();
}

fn settings(koko: &mut Koko, source: &str, args: &[Value]) {
    koko.settings_answer(&mut Store::default(), source, args)
        .unwrap();
}

fn with_settings_store(koko: &mut Koko) {
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
}

#[test]
fn arg_bool_non_finite_number_is_not_on() {
    use crate::settings_ui::{arg_bool, arg_bool_opt};
    for bogus in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(!arg_bool(&[Value::Number(bogus)], 0), "{bogus}");
        assert_eq!(arg_bool_opt(&[Value::Number(bogus)], 0), None);
    }
    assert!(arg_bool(&[Value::Number(1.0)], 0));
    assert!(!arg_bool(&[Value::Number(0.0)], 0));
    assert_eq!(arg_bool_opt(&[Value::Bool(true)], 0), Some(true));
    assert_eq!(arg_bool_opt(&[Value::str("true")], 0), None);
    assert_eq!(arg_bool_opt(&[], 0), None);
}

#[test]
fn settings_toggle_bogus_switch_persists_nothing() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    let value = |koko: &Koko| koko.settings_page.doc().extra.get("bogus_toggle").cloned();
    for args in [
        vec![Value::str("bogus_toggle")],
        vec![Value::str("bogus_toggle"), Value::Number(f64::NAN)],
        vec![Value::str("bogus_toggle"), Value::str("false")],
        vec![Value::str(""), Value::Bool(true)],
    ] {
        settings(&mut koko, "settingsToggle", &args);
        assert_eq!(value(&koko), None, "{args:?} persisted");
    }
    settings(
        &mut koko,
        "settingsToggle",
        &[Value::str("bogus_toggle"), Value::Bool(true)],
    );
    assert_eq!(value(&koko), Some(json!(true)));
    // A later bogus arg keeps the stored value.
    settings(&mut koko, "settingsToggle", &[Value::str("bogus_toggle")]);
    assert_eq!(value(&koko), Some(json!(true)));
}

#[test]
fn settings_switch_arms_keep_state_on_bogus_arg() {
    let mut koko = Koko::default();
    koko.settings_page.system_dark = true;
    koko.settings_page.pairing.allow_elevated = true;
    koko.settings_page.remove_stolen = true;
    koko.settings_page.add_account.advanced = true;
    koko.settings_page.add_account.make_default = true;
    for source in [
        "settingsSystemDark",
        "pairingElevated",
        "machineRemoveStolen",
        "accountAddAdvanced",
        "accountAddMakeDefault",
    ] {
        for args in [
            vec![],
            vec![Value::Number(f64::NAN)],
            vec![Value::str("off")],
        ] {
            settings(&mut koko, source, &args);
        }
    }
    assert!(koko.settings_page.system_dark);
    assert!(koko.settings_page.pairing.allow_elevated);
    assert!(koko.settings_page.remove_stolen);
    assert!(koko.settings_page.add_account.advanced);
    assert!(koko.settings_page.add_account.make_default);
    // Real switch readings still apply.
    settings(&mut koko, "pairingElevated", &[Value::Bool(false)]);
    assert!(!koko.settings_page.pairing.allow_elevated);
    settings(&mut koko, "settingsSystemDark", &[Value::Bool(false)]);
    assert!(!koko.settings_page.system_dark);
}

#[test]
fn agent_enabled_bogus_switch_disables_nothing() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    for args in [
        vec![Value::str("codex")],
        vec![Value::str("codex"), Value::Number(f64::NAN)],
        vec![Value::str(""), Value::Bool(false)],
    ] {
        onboarding(&mut koko, "agentEnabled", &args);
        assert!(
            koko.settings_page.doc().disabled_providers.is_empty(),
            "{args:?} disabled a provider"
        );
    }
    onboarding(
        &mut koko,
        "agentEnabled",
        &[Value::str("codex"), Value::Bool(false)],
    );
    assert_eq!(koko.settings_page.doc().disabled_providers, ["codex"]);
    onboarding(
        &mut koko,
        "agentEnabled",
        &[Value::str("codex"), Value::Bool(true)],
    );
    assert!(koko.settings_page.doc().disabled_providers.is_empty());
}

#[test]
fn agent_pick_and_default_ignore_empty_kind() {
    let mut koko = Koko::default();
    onboarding(&mut koko, "agentPick", &[Value::str("codex")]);
    onboarding(&mut koko, "agentMakeDefault", &[Value::str("codex")]);
    for args in [vec![], vec![Value::str("")], vec![Value::Number(1.0)]] {
        onboarding(&mut koko, "agentPick", &args);
        onboarding(&mut koko, "agentMakeDefault", &args);
    }
    assert_eq!(koko.onboarding.popover_kind, "codex");
    assert_eq!(koko.onboarding.picked_agent.as_deref(), Some("codex"));
}

#[test]
fn agent_sign_in_browser_empty_kind_starts_nothing() {
    let mut koko = Koko::default();
    onboarding(&mut koko, "agentSignInBrowser", &[Value::str("")]);
    onboarding(&mut koko, "agentSignInBrowser", &[]);
    assert!(koko.onboarding.transients.is_empty());
    onboarding(&mut koko, "agentSignInBrowser", &[Value::str("codex")]);
    assert!(koko.onboarding.transients["codex"].signing_in);
}

#[test]
fn projects_mode_bogus_keeps_chosen_scope() {
    use koko_core::onboarding::ImportMode;
    let mut koko = Koko::default();
    onboarding(&mut koko, "projectsMode", &[Value::str("none")]);
    assert_eq!(koko.onboarding.projects.mode, ImportMode::DontImport);
    for bogus in ["bogus", "", "ALL", "latest"] {
        onboarding(&mut koko, "projectsMode", &[Value::str(bogus)]);
        assert_eq!(
            koko.onboarding.projects.mode,
            ImportMode::DontImport,
            "{bogus:?} reset the import scope"
        );
    }
    onboarding(&mut koko, "projectsMode", &[Value::str("suggested")]);
    assert_eq!(koko.onboarding.projects.mode, ImportMode::Latest50);
    onboarding(&mut koko, "projectsMode", &[Value::str("all")]);
    assert_eq!(koko.onboarding.projects.mode, ImportMode::AllChats);
}

#[test]
fn prefs_theme_bogus_keeps_theme_and_stays_clean() {
    use koko_core::settings_model::ThemePreference;
    let mut koko = Koko::default();
    onboarding(&mut koko, "prefsTheme", &[Value::str("dark")]);
    assert_eq!(koko.onboarding.prefs.theme, ThemePreference::Dark);
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::Dark);
    koko.settings_page.dirty.appearance = false;
    for bogus in ["bogus", "", "Dark"] {
        onboarding(&mut koko, "prefsTheme", &[Value::str(bogus)]);
        assert_eq!(koko.onboarding.prefs.theme, ThemePreference::Dark);
        assert_eq!(koko.settings_page.prefs.theme, ThemePreference::Dark);
        assert!(
            !koko.settings_page.dirty.appearance,
            "{bogus:?} dirtied appearance prefs"
        );
    }
    onboarding(&mut koko, "prefsTheme", &[Value::str("system")]);
    assert_eq!(koko.onboarding.prefs.theme, ThemePreference::System);
}

#[test]
fn prefs_window_bogus_keeps_window_and_materials() {
    use koko_core::settings_model::WindowChoice;
    let mut koko = Koko::default();
    onboarding(&mut koko, "prefsWindow", &[Value::str("solid")]);
    assert_eq!(koko.onboarding.prefs.window, WindowChoice::Solid);
    let dark = koko.settings_page.prefs.dark_material;
    let light = koko.settings_page.prefs.light_material;
    koko.settings_page.dirty.appearance = false;
    for bogus in ["bogus", "", "translucent"] {
        onboarding(&mut koko, "prefsWindow", &[Value::str(bogus)]);
        assert_eq!(koko.onboarding.prefs.window, WindowChoice::Solid);
        assert_eq!(koko.settings_page.prefs.dark_material, dark);
        assert_eq!(koko.settings_page.prefs.light_material, light);
        assert!(!koko.settings_page.dirty.appearance);
    }
    onboarding(&mut koko, "prefsWindow", &[Value::str("sidebar")]);
    assert_eq!(
        koko.onboarding.prefs.window,
        WindowChoice::TranslucentSidebar
    );
}

#[test]
fn prefs_permission_bogus_persists_nothing() {
    use koko_protocol::composer::PermissionMode;
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    onboarding(&mut koko, "prefsPermission", &[Value::str("auto")]);
    assert_eq!(koko.onboarding.prefs.permission_mode, PermissionMode::Auto);
    koko.onboarding.permission_attempts = 3;
    for bogus in ["bogus", "", "full_access"] {
        onboarding(&mut koko, "prefsPermission", &[Value::str(bogus)]);
        assert_eq!(
            koko.onboarding.prefs.permission_mode,
            PermissionMode::Auto,
            "{bogus:?} reset the permission mode"
        );
        assert_eq!(koko.onboarding.permission_attempts, 3);
    }
    assert_eq!(
        koko.settings_page.doc().default_permission_mode,
        PermissionMode::Auto
    );
}

#[test]
fn prefs_adjust_bogus_switch_keeps_open_state() {
    let mut koko = Koko::default();
    onboarding(&mut koko, "prefsAdjust", &[Value::Bool(true)]);
    assert!(koko.onboarding.prefs_adjust_open);
    onboarding(&mut koko, "prefsAdjust", &[]);
    onboarding(&mut koko, "prefsAdjust", &[Value::Number(f64::NAN)]);
    assert!(koko.onboarding.prefs_adjust_open);
    onboarding(&mut koko, "prefsAdjust", &[Value::Bool(false)]);
    assert!(!koko.onboarding.prefs_adjust_open);
}

#[test]
fn add_project_group_repick_and_bogus_keep_scan() {
    let scan: koko_protocol::projects::ProjectsScanReposResult = serde_json::from_value(json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [{"path": "web", "name": "web"}, {"path": "api", "name": "api"}],
    }))
    .unwrap();
    let mut koko = Koko::default();
    let state = &mut koko.onboarding.add_project;
    state.open = true;
    state.group = true;
    state.step_scan = true;
    state.scan = Some(scan);
    state.scan_selected = vec!["web".to_string(), "api".to_string()];
    // Re-picking Group, a missing arg, and a non-bool arg all
    // keep the scan and its selection.
    for args in [
        vec![Value::Bool(true)],
        vec![],
        vec![Value::Number(f64::NAN)],
    ] {
        onboarding(&mut koko, "addProjectGroup", &args);
        let state = &koko.onboarding.add_project;
        assert!(state.group && state.step_scan, "{args:?}");
        assert!(state.scan.is_some(), "{args:?} dropped the scan");
        assert_eq!(state.scan_selected.len(), 2);
    }
    // Actually switching mode drops the stale scan.
    onboarding(&mut koko, "addProjectGroup", &[Value::Bool(false)]);
    let state = &koko.onboarding.add_project;
    assert!(!state.group && !state.step_scan);
    assert!(state.scan.is_none() && state.scan_selected.is_empty());
}

#[test]
fn add_project_group_onboarding_purpose_keeps_scan() {
    // The onboarding picker has no mode toggle; the arm must
    // not wipe its state when fired anyway.
    let mut koko = Koko::default();
    let state = &mut koko.onboarding.add_project;
    state.purpose = crate::onboarding_ui::AddProjectPurpose::Onboarding;
    state.step_scan = true;
    state.scan_selected = vec!["web".to_string()];
    state.problem = "keep me".to_string();
    onboarding(&mut koko, "addProjectGroup", &[Value::Bool(true)]);
    let state = &koko.onboarding.add_project;
    assert!(state.step_scan);
    assert_eq!(state.scan_selected, ["web"]);
    assert_eq!(state.problem, "keep me");
}

#[test]
fn toggle_arms_ignore_empty_id() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    for source in ["toggleProject", "toggleMore", "toggleOlder"] {
        koko.answer_m8(&mut store, source, &[Value::str("")]);
        koko.answer_m8(&mut store, source, &[]);
    }
    assert!(koko.collapsed.is_empty());
    assert!(koko.show_all.is_empty());
    assert!(koko.older_open.is_empty());
}
