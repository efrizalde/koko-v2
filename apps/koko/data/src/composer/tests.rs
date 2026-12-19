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
