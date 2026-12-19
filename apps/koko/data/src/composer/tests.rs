use super::completion_glyph;

#[test]
fn completion_glyph_classifies_file_rows_only() {
    let code = completion_glyph("anime", "file", "src/main.rs");
    assert!(code.starts_with("data:image/svg+xml,"), "{code}");
    // Extension decides: a doc and an image differ from code.
    assert_ne!(code, completion_glyph("anime", "file", "README.md"));
    assert_ne!(code, completion_glyph("anime", "image", "shot.png"));
    // Folder rows draw the folder glyph, not a document.
    assert_eq!(
        completion_glyph("anime", "folder", "Files"),
        koko_core::icons::icon_data_url("anime", koko_core::icons::IconKind::Folder)
    );
    // No file source: no glyph, symbol role stays.
    for icon in ["thread", "skill", "plugin", "command", "settings", "attach"] {
        assert_eq!(completion_glyph("anime", icon, "Anything"), "", "{icon}");
    }
    // Pack choice re-skins the same row.
    assert_ne!(code, completion_glyph("kawaii", "file", "src/main.rs"));
}

#[test]
fn civil_from_days_epoch_leap_years_and_before() {
    assert_eq!(super::civil_from_days(0), (1970, 1, 1));
    assert_eq!(super::civil_from_days(-1), (1969, 12, 31));
    assert_eq!(super::civil_from_days(20_806), (2026, 12, 19));
    // 2000 and 2024 are leap years; 1900 and 2100 are not, so
    // March 1 follows Feb 28 there (no Feb 29 in between).
    assert_eq!(super::civil_from_days(11_016), (2000, 2, 29));
    assert_eq!(super::civil_from_days(19_782), (2024, 2, 29));
    assert_eq!(super::civil_from_days(-25_508), (1900, 3, 1));
    assert_eq!(super::civil_from_days(-25_509), (1900, 2, 28));
    assert_eq!(super::civil_from_days(47_541), (2100, 3, 1));
    assert_eq!(super::civil_from_days(47_540), (2100, 2, 28));
}
