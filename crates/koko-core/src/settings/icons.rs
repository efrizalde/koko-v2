//! Icon sets / packs (#1087/#1100): catalogue and selection
//! state; artwork itself is a packaging concern.

use std::collections::BTreeSet;

// ---- icon sets / packs (#1087/#1100) ----

/// One icon pack in the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconPack {
    /// Pack id (persisted selection value).
    pub id: &'static str,
    /// Picker label.
    pub name: &'static str,
    /// Picker subtitle.
    pub subtitle: &'static str,
    /// Ships in the app and works offline with no download.
    pub predownloaded: bool,
    /// `currentColor` ink in main's artwork. The data-URL glyph
    /// channel cannot inherit a tint (an SVG loaded as an image
    /// resolves `currentColor` to black), so these packs draw in
    /// fixed mid-tone ink here; see `crate::icons`.
    pub tintable: bool,
}

/// Whether a pack's glyphs follow the caller's tint
/// (`currentColor` ink) or carry fixed colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackTint {
    Tintable,
    Fixed,
}

/// One predownloaded catalogue entry (ships in the app).
const fn predownloaded_pack(
    id: &'static str,
    name: &'static str,
    subtitle: &'static str,
    tint: PackTint,
) -> IconPack {
    IconPack {
        id,
        name,
        subtitle,
        predownloaded: true,
        tintable: matches!(tint, PackTint::Tintable),
    }
}

/// The six predownloaded sets, in picker order (main's catalogue head).
pub const PREDOWNLOADED_PACKS: &[IconPack] = &[
    predownloaded_pack(
        "anime",
        "Anime",
        "Cel colour, ink outlines",
        PackTint::Fixed,
    ),
    predownloaded_pack(
        "kawaii",
        "Kawaii",
        "Pastel shapes, tiny faces",
        PackTint::Fixed,
    ),
    predownloaded_pack(
        "kubai",
        "Kubai",
        "Layered blue, soft depth",
        PackTint::Fixed,
    ),
    predownloaded_pack(
        "current",
        "Current",
        "Duotone silhouettes",
        PackTint::Tintable,
    ),
    predownloaded_pack("line", "Line", "Mid-tone outline", PackTint::Tintable),
    predownloaded_pack("clay", "Clay", "Soft faux-3D clay", PackTint::Fixed),
];

/// Default icon set id.
pub const DEFAULT_ICON_SET: &str = "anime";

/// Icon-pack selection state: the chosen set plus which downloadable
/// packs are installed. Download/install/delete (fetch, sanitize,
/// SHA-256 verify, atomic install in main) is a platform concern; this
/// state only decides what can draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconSelection {
    selected: String,
    installed: BTreeSet<String>,
}

impl Default for IconSelection {
    fn default() -> Self {
        Self {
            selected: DEFAULT_ICON_SET.to_string(),
            installed: BTreeSet::new(),
        }
    }
}

impl IconSelection {
    /// Resolve a persisted value: itself only when that set can draw
    /// (predownloaded, or downloaded and installed); anything else —
    /// unknown, deleted, corrupt — reads as the default.
    #[must_use]
    pub fn resolve(saved: Option<&str>, installed: BTreeSet<String>) -> Self {
        let mut selection = Self {
            selected: DEFAULT_ICON_SET.to_string(),
            installed,
        };
        if let Some(id) = saved {
            selection.select(id);
        }
        selection
    }

    /// Whether `id` can draw right now.
    #[must_use]
    pub fn can_draw(&self, id: &str) -> bool {
        PREDOWNLOADED_PACKS.iter().any(|p| p.id == id) || self.installed.contains(id)
    }

    /// Select a set. A set that cannot draw resolves to the default
    /// rather than blank glyphs; returns the effective selection.
    pub fn select(&mut self, id: &str) -> &str {
        self.selected = if self.can_draw(id) {
            id.to_string()
        } else {
            DEFAULT_ICON_SET.to_string()
        };
        &self.selected
    }

    /// Effective selection.
    #[must_use]
    pub fn selected(&self) -> &str {
        &self.selected
    }

    /// Mark a downloadable pack installed (after verified install).
    pub fn mark_installed(&mut self, id: &str) {
        self.installed.insert(id.to_string());
    }

    /// Mark a pack deleted; deleting the active set falls back to the
    /// default immediately.
    pub fn mark_deleted(&mut self, id: &str) {
        self.installed.remove(id);
        // Fall back only when the active set can no longer draw; a
        // predownloaded set is not deletable and stays selected.
        if self.selected == id && !self.can_draw(id) {
            self.selected = DEFAULT_ICON_SET.to_string();
        }
    }

    /// Installed downloadable pack ids.
    #[must_use]
    pub fn installed(&self) -> &BTreeSet<String> {
        &self.installed
    }
}
