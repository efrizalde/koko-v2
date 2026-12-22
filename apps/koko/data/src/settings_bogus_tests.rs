//! Bogus settings-local/edit arg tests: the onboarding prefs
//! arms already reject unknown enum values, but the settings
//! page's own `settingsLocal`/`settingsEdit` arms read them
//! through defaulting parsers — an unknown theme/density/
//! notes-home/window value reset the chosen preference, a
//! missing switch flag read as off, a bogus material variant
//! edited the light variant, and a garbage typed edit
//! re-enabled providers, denied MCP servers, or cleared the
//! compaction threshold. Every arm below must act on
//! nothing; real readings still apply.

use super::*;
use koko_core::settings_model::{
    GlobalNotesHome, MaterialKind, MaterialPlatform, ThemePreference, TranscriptDensity,
};

fn settings(koko: &mut Koko, source: &str, args: &[Value]) {
    koko.settings_answer(&mut Store::default(), source, args)
        .unwrap();
}

/// Fires `settingsLocal` the way the contract does:
/// (key, text, number, flag).
fn local(koko: &mut Koko, key: &str, text: &str, number: f64, flag: bool) {
    settings(
        koko,
        "settingsLocal",
        &[
            Value::str(key),
            Value::str(text),
            Value::Number(number),
            Value::Bool(flag),
        ],
    );
}

fn with_settings_store(koko: &mut Koko) {
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
}

#[test]
fn settings_local_theme_bogus_keeps_theme_and_stays_clean() {
    let mut koko = Koko::default();
    local(&mut koko, "theme", "dark", 0.0, false);
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::Dark);
    koko.settings_page.dirty.appearance = false;
    for bogus in ["bogus", "", "Dark", "auto"] {
        local(&mut koko, "theme", bogus, 0.0, false);
        assert_eq!(
            koko.settings_page.prefs.theme,
            ThemePreference::Dark,
            "{bogus:?} reset the theme"
        );
        assert!(!koko.settings_page.dirty.appearance, "{bogus:?} dirtied");
    }
    local(&mut koko, "theme", "system", 0.0, false);
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::System);
}

#[test]
fn settings_local_density_and_notes_bogus_keep_choices() {
    let mut koko = Koko::default();
    local(&mut koko, "density", "minimal", 0.0, false);
    local(&mut koko, "globalNotes", "separate", 0.0, false);
    assert_eq!(
        koko.settings_page.prefs.transcript_density,
        TranscriptDensity::Minimal
    );
    assert_eq!(
        koko.settings_page.prefs.global_notes_home,
        GlobalNotesHome::Separate
    );
    koko.settings_page.dirty.app = false;
    koko.settings_page.dirty.notes = false;
    for bogus in ["bogus", "", "Minimal", "hide"] {
        local(&mut koko, "density", bogus, 0.0, false);
        assert_eq!(
            koko.settings_page.prefs.transcript_density,
            TranscriptDensity::Minimal,
            "{bogus:?} reset the density"
        );
    }
    for bogus in ["bogus", "", "Separate", "per-environment"] {
        local(&mut koko, "globalNotes", bogus, 0.0, false);
        assert_eq!(
            koko.settings_page.prefs.global_notes_home,
            GlobalNotesHome::Separate,
            "{bogus:?} reset the notes home"
        );
    }
    assert!(!koko.settings_page.dirty.app);
    assert!(!koko.settings_page.dirty.notes);
    local(&mut koko, "density", "all", 0.0, false);
    local(&mut koko, "globalNotes", "shared", 0.0, false);
    assert_eq!(
        koko.settings_page.prefs.transcript_density,
        TranscriptDensity::All
    );
    assert_eq!(
        koko.settings_page.prefs.global_notes_home,
        GlobalNotesHome::Shared
    );
}

#[test]
fn settings_local_use_variant_bogus_keeps_theme() {
    let mut koko = Koko::default();
    local(&mut koko, "useVariant:dark", "", 0.0, false);
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::Dark);
    koko.settings_page.dirty.appearance = false;
    for key in ["useVariant:bogus", "useVariant", "useVariant:"] {
        local(&mut koko, key, "", 0.0, false);
        assert_eq!(
            koko.settings_page.prefs.theme,
            ThemePreference::Dark,
            "{key:?} switched the theme"
        );
        assert!(!koko.settings_page.dirty.appearance, "{key:?} dirtied");
    }
    local(&mut koko, "useVariant:light", "", 0.0, false);
    assert_eq!(koko.settings_page.prefs.theme, ThemePreference::Light);
}

#[test]
fn settings_local_window_choice_bogus_keeps_materials() {
    let mut koko = Koko::default();
    local(&mut koko, "windowChoice", "solid", 0.0, false);
    let dark = koko.settings_page.prefs.dark_material;
    let light = koko.settings_page.prefs.light_material;
    assert_eq!(dark.material, MaterialKind::Solid);
    koko.settings_page.dirty.appearance = false;
    for bogus in ["bogus", "", "translucent", "sidebar-only"] {
        local(&mut koko, "windowChoice", bogus, 0.0, false);
        assert_eq!(koko.settings_page.prefs.dark_material, dark, "{bogus:?}");
        assert_eq!(koko.settings_page.prefs.light_material, light, "{bogus:?}");
        assert!(!koko.settings_page.dirty.appearance, "{bogus:?} dirtied");
    }
    local(&mut koko, "windowChoice", "sidebar", 0.0, false);
    assert_eq!(
        koko.settings_page.prefs.dark_material.material,
        MaterialKind::Translucent
    );
}

#[test]
fn settings_local_switch_bogus_flag_keeps_state() {
    let mut koko = Koko::default();
    koko.settings_page.prefs.ask_before_close = true;
    koko.settings_page.prefs.file_wrap = true;
    for key in ["askBeforeClose", "fileWrap"] {
        for args in [
            vec![Value::str(key)],
            vec![Value::str(key), Value::str(""), Value::Number(0.0)],
            vec![
                Value::str(key),
                Value::str(""),
                Value::Number(0.0),
                Value::Number(f64::NAN),
            ],
            vec![
                Value::str(key),
                Value::str(""),
                Value::Number(0.0),
                Value::str("off"),
            ],
        ] {
            settings(&mut koko, "settingsLocal", &args);
        }
    }
    assert!(koko.settings_page.prefs.ask_before_close);
    assert!(koko.settings_page.prefs.file_wrap);
    assert!(!koko.settings_page.dirty.gpuix);
    // Real switch readings still apply.
    local(&mut koko, "askBeforeClose", "", 0.0, false);
    local(&mut koko, "fileWrap", "", 0.0, false);
    assert!(!koko.settings_page.prefs.ask_before_close);
    assert!(!koko.settings_page.prefs.file_wrap);
}

#[test]
fn settings_local_sidebar_only_bogus_flag_keeps_scope() {
    let mut koko = Koko::default();
    let material = &mut koko.settings_page.prefs.dark_material;
    material.material = MaterialKind::Translucent;
    material.content_opacity = 100;
    material.last_content_opacity = 80;
    assert!(material.sidebar_only());
    for args in [
        vec![Value::str("sidebarOnly:dark")],
        vec![
            Value::str("sidebarOnly:dark"),
            Value::str(""),
            Value::Number(0.0),
            Value::Number(f64::NAN),
        ],
    ] {
        settings(&mut koko, "settingsLocal", &args);
        assert!(
            koko.settings_page.prefs.dark_material.sidebar_only(),
            "{args:?} widened the translucency scope"
        );
    }
    local(&mut koko, "sidebarOnly:dark", "", 0.0, false);
    assert!(!koko.settings_page.prefs.dark_material.sidebar_only());
    local(&mut koko, "sidebarOnly:dark", "", 0.0, true);
    assert!(koko.settings_page.prefs.dark_material.sidebar_only());
}

#[test]
fn settings_local_window_bogus_text_keeps_material() {
    let mut koko = Koko::default();
    local(&mut koko, "window:dark", "solid", 0.0, false);
    assert_eq!(
        koko.settings_page.prefs.dark_material.material,
        MaterialKind::Solid
    );
    koko.settings_page.dirty.appearance = false;
    for bogus in ["bogus", "", "Solid", "glass"] {
        local(&mut koko, "window:dark", bogus, 0.0, false);
        assert_eq!(
            koko.settings_page.prefs.dark_material.material,
            MaterialKind::Solid,
            "{bogus:?} made the window translucent"
        );
        assert!(!koko.settings_page.dirty.appearance, "{bogus:?} dirtied");
    }
    local(&mut koko, "window:dark", "translucent", 0.0, false);
    assert_eq!(
        koko.settings_page.prefs.dark_material.material,
        MaterialKind::Translucent
    );
}

#[test]
fn settings_local_bogus_variant_edits_neither_variant() {
    let mut koko = Koko::default();
    koko.settings_page.backdrop_light = "acrylic".to_string();
    let dark = koko.settings_page.prefs.dark_material;
    let light = koko.settings_page.prefs.light_material;
    for (key, text, number) in [
        ("window:bogus", "solid", 0.0),
        ("window", "solid", 0.0),
        ("sidebarOpacity:bogus", "", 12.0),
        ("contentOpacity:bogus", "", 12.0),
        ("blur:bogus", "", 12.0),
        ("blurAuto:bogus", "", 0.0),
        ("backdrop:bogus", "mica", 0.0),
        ("resetAdvanced:bogus", "", 0.0),
        ("advancedToggle:bogus", "", 0.0),
        ("advancedToggle", "", 0.0),
    ] {
        local(&mut koko, key, text, number, true);
    }
    assert_eq!(koko.settings_page.prefs.dark_material, dark);
    assert_eq!(koko.settings_page.prefs.light_material, light);
    assert_eq!(koko.settings_page.backdrop_light, "acrylic");
    assert_eq!(koko.settings_page.advanced_light, None);
    assert_eq!(koko.settings_page.advanced_dark, None);
    assert!(!koko.settings_page.dirty.appearance);
    // The real variants still edit.
    local(&mut koko, "sidebarOpacity:light", "", 12.0, false);
    assert_eq!(koko.settings_page.prefs.light_material.sidebar_opacity, 12);
}

#[test]
fn settings_local_backdrop_bogus_keeps_choice_and_row_shows_it() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    local(&mut koko, "backdrop:dark", "acrylic", 0.0, false);
    assert_eq!(koko.settings_page.backdrop_dark, "acrylic");
    koko.settings_page.dirty.appearance = false;
    for bogus in ["bogus", "", "Acrylic", "none"] {
        local(&mut koko, "backdrop:dark", bogus, 0.0, false);
        assert_eq!(
            koko.settings_page.backdrop_dark, "acrylic",
            "{bogus:?} replaced the backdrop"
        );
        assert!(!koko.settings_page.dirty.appearance, "{bogus:?} dirtied");
    }
    // The Windows backdrop row shows the stored choice, not a
    // hardcoded default.
    koko.settings_page.platform = MaterialPlatform::Windows;
    koko.settings_page.tab = koko_core::settings_model::SettingsTab::Appearance;
    koko.settings_page.advanced_dark = Some(true);
    let ctx = koko.settings_ctx();
    let row = koko
        .settings_page
        .sections(&ctx)
        .into_iter()
        .flat_map(|section| section.rows)
        .find(|row| row.id == "backdrop-dark")
        .expect("backdrop row");
    assert_eq!(row.value, "acrylic");
    local(&mut koko, "backdrop:dark", "mica", 0.0, false);
    assert_eq!(koko.settings_page.backdrop_dark, "mica");
}

#[test]
fn settings_local_zoom_bogus_number_keeps_zoom() {
    let mut koko = Koko::default();
    local(&mut koko, "zoom", "", 1.25, false);
    let zoom = koko.settings_page.prefs.ui_zoom;
    assert!(zoom > 1.0, "real zoom applies: {zoom}");
    assert_eq!(koko.shell.zoom, zoom);
    let rev = koko.shell.zoom_rev;
    koko.settings_page.dirty.app = false;
    for bogus in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0] {
        local(&mut koko, "zoom", "", bogus, false);
        assert_eq!(
            koko.settings_page.prefs.ui_zoom, zoom,
            "{bogus} reset the zoom"
        );
        assert_eq!(koko.shell.zoom, zoom);
        assert_eq!(koko.shell.zoom_rev, rev);
        assert!(!koko.settings_page.dirty.app, "{bogus} dirtied");
    }
    // A missing number arg reads as 0 and must also keep it.
    settings(&mut koko, "settingsLocal", &[Value::str("zoom")]);
    assert_eq!(koko.settings_page.prefs.ui_zoom, zoom);
    local(&mut koko, "zoom", "", 1.0, false);
    assert_eq!(koko.settings_page.prefs.ui_zoom, 1.0);
}

#[test]
fn settings_platform_bogus_keeps_platform() {
    let mut koko = Koko::default();
    settings(&mut koko, "settingsPlatform", &[Value::str("windows")]);
    assert_eq!(koko.settings_page.platform, MaterialPlatform::Windows);
    for bogus in ["bogus", "", "Windows", "win32"] {
        settings(&mut koko, "settingsPlatform", &[Value::str(bogus)]);
        assert_eq!(
            koko.settings_page.platform,
            MaterialPlatform::Windows,
            "{bogus:?} reset the platform"
        );
    }
    settings(&mut koko, "settingsPlatform", &[]);
    assert_eq!(koko.settings_page.platform, MaterialPlatform::Windows);
    settings(&mut koko, "settingsPlatform", &[Value::str("macos")]);
    assert_eq!(koko.settings_page.platform, MaterialPlatform::MacOs);
    settings(&mut koko, "settingsPlatform", &[Value::str("none")]);
    assert_eq!(koko.settings_page.platform, MaterialPlatform::None);
}

#[test]
fn settings_edit_disabled_provider_bogus_value_keeps_disabled() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    settings(
        &mut koko,
        "settingsToggle",
        &[Value::str("disabled_providers.codex"), Value::Bool(false)],
    );
    assert_eq!(koko.settings_page.doc().disabled_providers, ["codex"]);
    for bogus in ["banana", "", "1", "null", "\"true\""] {
        settings(
            &mut koko,
            "settingsEdit",
            &[Value::str("disabled_providers.codex"), Value::str(bogus)],
        );
        assert_eq!(
            koko.settings_page.doc().disabled_providers,
            ["codex"],
            "{bogus:?} re-enabled the provider"
        );
    }
    // An empty kind names nobody.
    settings(
        &mut koko,
        "settingsEdit",
        &[Value::str("disabled_providers."), Value::str("false")],
    );
    assert_eq!(koko.settings_page.doc().disabled_providers, ["codex"]);
    settings(
        &mut koko,
        "settingsEdit",
        &[Value::str("disabled_providers.codex"), Value::str("true")],
    );
    assert!(koko.settings_page.doc().disabled_providers.is_empty());
}

#[test]
fn settings_edit_coordinator_mcp_bogus_value_keeps_allowlist() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    let allowed = |koko: &Koko| {
        koko.settings_page
            .doc()
            .coordinator_mcp_servers
            .get("claude")
            .cloned()
            .unwrap_or_default()
    };
    settings(
        &mut koko,
        "settingsToggle",
        &[
            Value::str("coordinator_mcp_servers.claude.fs"),
            Value::Bool(true),
        ],
    );
    assert_eq!(allowed(&koko), ["fs"]);
    for bogus in ["banana", "", "0", "null"] {
        settings(
            &mut koko,
            "settingsEdit",
            &[
                Value::str("coordinator_mcp_servers.claude.fs"),
                Value::str(bogus),
            ],
        );
        assert_eq!(allowed(&koko), ["fs"], "{bogus:?} denied the server");
    }
    // Empty kind/server name nobody.
    for path in [
        "coordinator_mcp_servers..fs",
        "coordinator_mcp_servers.claude.",
    ] {
        settings(
            &mut koko,
            "settingsEdit",
            &[Value::str(path), Value::str("true")],
        );
    }
    let doc = koko.settings_page.doc();
    assert!(!doc.coordinator_mcp_servers.contains_key(""));
    assert_eq!(allowed(&koko), ["fs"]);
    settings(
        &mut koko,
        "settingsEdit",
        &[
            Value::str("coordinator_mcp_servers.claude.fs"),
            Value::str("false"),
        ],
    );
    assert!(allowed(&koko).is_empty());
}

#[test]
fn settings_edit_compaction_garbage_keeps_threshold() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    let path = "compaction.auto_compact_tokens.claude-code";
    let tokens = |koko: &Koko| {
        serde_json::to_value(koko.settings_page.doc()).unwrap()["compaction"]["auto_compact_tokens"]
            ["claude-code"]
            .clone()
    };
    settings(
        &mut koko,
        "settingsEdit",
        &[Value::str(path), Value::str("200000")],
    );
    assert_eq!(tokens(&koko), json!(200_000));
    for bogus in ["banana", "-5", "200000.5", "true", "null", "[200000]"] {
        settings(
            &mut koko,
            "settingsEdit",
            &[Value::str(path), Value::str(bogus)],
        );
        assert_eq!(
            tokens(&koko),
            json!(200_000),
            "{bogus:?} cleared or replaced the threshold"
        );
    }
    // An empty provider names nobody.
    settings(
        &mut koko,
        "settingsEdit",
        &[
            Value::str("compaction.auto_compact_tokens."),
            Value::str("300000"),
        ],
    );
    let doc = serde_json::to_value(koko.settings_page.doc()).unwrap();
    assert!(
        doc["compaction"]["auto_compact_tokens"]
            .get("")
            .is_none_or(serde_json::Value::is_null),
        "empty provider stored: {doc}"
    );
    // The Default choice still clears.
    settings(
        &mut koko,
        "settingsEdit",
        &[Value::str(path), Value::str("Default")],
    );
    assert!(tokens(&koko).is_null());
}

#[test]
fn settings_edit_empty_path_persists_nothing() {
    let mut koko = Koko::default();
    with_settings_store(&mut koko);
    let before = serde_json::to_value(koko.settings_page.doc()).unwrap();
    for args in [
        vec![Value::str(""), Value::str("true")],
        vec![Value::str(""), Value::str("banana")],
        vec![],
    ] {
        settings(&mut koko, "settingsEdit", &args);
    }
    assert_eq!(
        serde_json::to_value(koko.settings_page.doc()).unwrap(),
        before
    );
    assert!(!koko.settings_page.row_status.contains_key(""));
    // A real path still edits.
    settings(
        &mut koko,
        "settingsEdit",
        &[Value::str("bogus_toggle"), Value::str("true")],
    );
    assert_eq!(
        koko.settings_page.doc().extra.get("bogus_toggle"),
        Some(&json!(true))
    );
}
