//! Bogus numeric-arg tests: a plain `as u64`/`as usize` cast
//! saturates -1/NaN to 0 and infinity to the type maximum, and
//! `f64::clamp` passes NaN through. Every arm below used to
//! turn a bogus number into a real persisted/sent value (or an
//! overflowing delta) instead of acting on nothing.

use super::*;

#[test]
fn arg_u64_rejects_bogus_counts() {
    for bogus in [-1.0, f64::NAN, f64::INFINITY, 1.5, 1e30] {
        assert_eq!(arg_u64(&[Value::Number(bogus)], 0), None, "{bogus}");
    }
    assert_eq!(arg_u64(&[Value::str("7")], 0), None);
    assert_eq!(arg_u64(&[], 0), None);
    assert_eq!(arg_u64(&[Value::Number(0.0)], 0), Some(0));
    assert_eq!(arg_u64(&[Value::Number(4096.0)], 0), Some(4096));
}

#[test]
fn pairing_expiry_only_accepts_offered_options() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    for bogus in [f64::INFINITY, f64::NAN, -3600.0, 3600.5, 12345.0, 1e30] {
        koko.settings_answer(&mut store, "pairingExpiry", &[Value::Number(bogus)])
            .unwrap();
        assert_eq!(
            koko.settings_page.pairing.expiry_secs, 0,
            "bogus expiry {bogus} must not stick"
        );
    }
    koko.settings_answer(&mut store, "pairingExpiry", &[Value::Number(86_400.0)])
        .unwrap();
    assert_eq!(koko.settings_page.pairing.expiry_secs, 86_400);
    // A later bogus value keeps the chosen expiry.
    koko.settings_answer(&mut store, "pairingExpiry", &[Value::Number(f64::INFINITY)])
        .unwrap();
    assert_eq!(koko.settings_page.pairing.expiry_secs, 86_400);
}

#[test]
fn pairing_role_rejects_unknown_and_resets_elevated_approval() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    assert_eq!(koko.settings_page.pairing.role, "agent");
    for bogus in ["superuser", "Admin", "", "admin "] {
        koko.settings_answer(&mut store, "pairingRole", &[Value::str(bogus)])
            .unwrap();
        assert_eq!(koko.settings_page.pairing.role, "agent", "{bogus:?}");
    }
    koko.settings_answer(&mut store, "pairingRole", &[Value::str("admin")])
        .unwrap();
    koko.settings_answer(&mut store, "pairingElevated", &[Value::Bool(true)])
        .unwrap();
    assert!(koko.settings_page.pairing.allow_elevated);
    // Re-picking the same role keeps the approval; changing
    // role drops it (it covered the previous role's scope).
    koko.settings_answer(&mut store, "pairingRole", &[Value::str("admin")])
        .unwrap();
    assert!(koko.settings_page.pairing.allow_elevated);
    koko.settings_answer(&mut store, "pairingRole", &[Value::str("operator")])
        .unwrap();
    assert_eq!(koko.settings_page.pairing.role, "operator");
    assert!(
        !koko.settings_page.pairing.allow_elevated,
        "approval must not carry across roles"
    );
}

#[test]
fn settings_number_bogus_value_persists_nothing() {
    let mut koko = Koko::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
    let value = |koko: &Koko| koko.settings_page.doc().extra.get("bogus_number").cloned();
    let mut store = Store::default();
    for bogus in [-1.0, f64::NAN, f64::INFINITY, 1e30] {
        koko.settings_answer(
            &mut store,
            "settingsNumber",
            &[Value::str("bogus_number"), Value::Number(bogus)],
        )
        .unwrap();
        assert_eq!(value(&koko), None, "bogus number {bogus} persisted");
    }
    koko.settings_answer(
        &mut store,
        "settingsNumber",
        &[Value::str("bogus_number"), Value::Number(3.0)],
    )
    .unwrap();
    assert_eq!(value(&koko), Some(json!(3)));
}

#[test]
fn material_sliders_keep_current_on_non_finite() {
    let mut koko = Koko::default();
    let before = koko.settings_page.prefs.dark_material;
    let mut store = Store::default();
    for name in ["sidebarOpacity", "contentOpacity", "surfaceOpacity", "blur"] {
        koko.settings_answer(
            &mut store,
            "settingsLocal",
            &[
                Value::str(&format!("{name}:dark")),
                Value::str(""),
                Value::Number(f64::NAN),
                Value::Bool(false),
            ],
        )
        .unwrap();
    }
    assert_eq!(koko.settings_page.prefs.dark_material, before);
    // A real slider value still applies (and clamps).
    koko.settings_answer(
        &mut store,
        "settingsLocal",
        &[
            Value::str("sidebarOpacity:dark"),
            Value::str(""),
            Value::Number(250.0),
            Value::Bool(false),
        ],
    )
    .unwrap();
    assert_eq!(koko.settings_page.prefs.dark_material.sidebar_opacity, 100);
}

#[test]
fn dock_resize_non_finite_keeps_width() {
    let mut koko = Koko::default();
    let width = koko.shell.dock.width;
    let mut store = Store::default();
    for bogus in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        koko.shell_answer(&mut store, "dockResize", &[Value::Number(bogus)]);
        assert_eq!(koko.shell.dock.width, width, "{bogus}");
        assert!(!koko.shell.persist_dirty, "{bogus} persists nothing");
    }
    koko.shell_answer(&mut store, "dockResize", &[Value::Number(1e30)]);
    assert!(koko.shell.dock.width.is_finite());
    assert!(koko.shell.dock.width > width, "huge width clamps to max");
}

#[test]
fn space_pick_index_bogus_picks_nothing() {
    let mut koko = Koko::default();
    koko.shell.spaces = vec![
        koko_protocol::surfaces::Space {
            id: "s1".to_string(),
            ..Default::default()
        },
        koko_protocol::surfaces::Space {
            id: "s2".to_string(),
            ..Default::default()
        },
    ];
    let mut store = Store::default();
    for bogus in [-1.0, f64::NAN, 0.5, 1.9, f64::INFINITY] {
        koko.shell_answer(&mut store, "spacePickIndex", &[Value::Number(bogus)]);
        assert_eq!(koko.shell.active_space, None, "bogus index {bogus}");
    }
    koko.shell_answer(&mut store, "spacePickIndex", &[Value::Number(1.0)]);
    assert_eq!(koko.shell.active_space.as_deref(), Some("s2"));
}

#[test]
fn palette_move_huge_delta_clamps_instead_of_overflowing() {
    let mut koko = Koko::default();
    let rows = koko.shell_palette_rows().len();
    assert!(rows > 1);
    koko.shell.palette.selected = 1;
    let mut store = Store::default();
    koko.shell_answer(&mut store, "paletteMove", &[Value::Number(1e30)]);
    assert_eq!(koko.shell.palette.selected, rows - 1);
    koko.shell_answer(&mut store, "paletteMove", &[Value::Number(-1e30)]);
    assert_eq!(koko.shell.palette.selected, 0);
    koko.shell_answer(&mut store, "paletteMove", &[Value::Number(f64::NAN)]);
    assert_eq!(koko.shell.palette.selected, 0, "NaN delta moves nothing");
}

#[test]
fn zoom_step_extreme_delta_clamps() {
    let mut koko = Koko::default();
    koko.shell_zoom_step(i64::MAX);
    let top = koko.shell.zoom;
    koko.shell_zoom_step(i64::MAX);
    assert_eq!(koko.shell.zoom, top, "already at the top step");
    koko.shell_zoom_step(i64::MIN);
    assert!(koko.shell.zoom < top);
    let bottom = koko.shell.zoom;
    koko.shell_zoom_step(i64::MIN);
    assert_eq!(koko.shell.zoom, bottom, "already at the bottom step");
}

#[test]
fn composer_caret_bogus_never_saturates() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.composer_answer(
        &mut store,
        "composerEdit",
        &[Value::str("hello"), Value::Number(f64::INFINITY)],
    )
    .unwrap();
    assert_eq!(koko.composer.caret, 5, "bogus caret lands at text end");
    koko.composer_answer(&mut store, "composerCaret", &[Value::Number(2.0)])
        .unwrap();
    assert_eq!(koko.composer.caret, 2);
    for bogus in [-1.0, f64::NAN, 1.5, f64::INFINITY] {
        koko.composer_answer(&mut store, "composerCaret", &[Value::Number(bogus)])
            .unwrap();
        assert_eq!(koko.composer.caret, 2, "bogus caret {bogus}");
    }
    // A caret past the text clamps to the text on edit.
    koko.composer_answer(
        &mut store,
        "composerEdit",
        &[Value::str("hi"), Value::Number(999.0)],
    )
    .unwrap();
    assert_eq!(koko.composer.caret, 2);
}

#[test]
fn attachment_size_bogus_is_unknown_not_max() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let key = koko.composer_key();
    // No size field in the line: the fallback arg is the size.
    let _ = koko.composer_answer(
        &mut store,
        "addAttachment",
        &[
            Value::str("/tmp/a.txt\ta.txt"),
            Value::str(""),
            Value::Number(f64::INFINITY),
        ],
    );
    let draft = &koko.composer.drafts[&key];
    assert_eq!(draft.attachments.len(), 1);
    assert_eq!(draft.attachments[0].size, 0, "bogus size is unknown (0)");
}

#[test]
fn tick_bogus_scroll_metrics_keep_previous() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let tick = |koko: &mut Koko, store: &mut Store, top: f64, height: f64| {
        koko.answer_shell(
            store,
            "tick",
            &[
                Value::Number(0.0),
                Value::Number(top),
                Value::Number(600.0),
                Value::Number(height),
                Value::str("row-1"),
                Value::Number(12.0),
            ],
        );
    };
    tick(&mut koko, &mut store, 120.0, 4000.0);
    assert_eq!(koko.transcript_scroll_top, 120.0);
    assert_eq!(koko.transcript_scroll_height, 4000.0);
    tick(&mut koko, &mut store, f64::NAN, -5.0);
    assert_eq!(koko.transcript_scroll_top, 120.0, "NaN top keeps previous");
    assert_eq!(
        koko.transcript_scroll_height, 4000.0,
        "negative height keeps previous"
    );
    tick(&mut koko, &mut store, f64::INFINITY, 5000.0);
    assert_eq!(koko.transcript_scroll_top, 120.0);
    assert_eq!(koko.transcript_scroll_height, 5000.0, "real height applies");
}
