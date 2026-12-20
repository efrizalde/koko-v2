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
        // Padding is not part of a pack id: a persisted
        // " neon " is the installed neon pack, and a blank
        // entry installs nothing.
        let installed = installed
            .into_iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect();
        let mut selection = Self {
            selected: DEFAULT_ICON_SET.to_string(),
            installed,
        };
        if let Some(id) = saved {
            selection.select(id);
        }
        selection
    }

    /// Whether `id` can draw right now. Padding is not
    /// part of a pack id; a blank id names no pack even if
    /// a corrupt installed set contains one.
    #[must_use]
    pub fn can_draw(&self, id: &str) -> bool {
        let id = id.trim();
        !id.is_empty()
            && (PREDOWNLOADED_PACKS.iter().any(|p| p.id == id) || self.installed.contains(id))
    }

    /// Select a set. A set that cannot draw resolves to the default
    /// rather than blank glyphs; returns the effective selection.
    pub fn select(&mut self, id: &str) -> &str {
        self.selected = if self.can_draw(id) {
            id.trim().to_string()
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
        let id = id.trim();
        if !id.is_empty() {
            self.installed.insert(id.to_string());
        }
    }

    /// Mark a pack deleted; deleting the active set falls back to the
    /// default immediately.
    pub fn mark_deleted(&mut self, id: &str) {
        let id = id.trim();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    #[test]
    fn catalogue_is_unique_and_default_predownloaded() {
        let mut ids: Vec<&str> = PREDOWNLOADED_PACKS.iter().map(|p| p.id).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "pack ids are unique");
        assert!(PREDOWNLOADED_PACKS.iter().all(|p| p.predownloaded));
        assert!(ids.contains(&DEFAULT_ICON_SET));
        assert_eq!(IconSelection::default().selected(), DEFAULT_ICON_SET);
    }

    #[test]
    fn resolve_falls_back_when_saved_cannot_draw() {
        // Predownloaded and installed downloadable sets resolve
        // as themselves; unknown/deleted/corrupt values and a
        // missing value read as the default, never blank.
        assert_eq!(
            IconSelection::resolve(Some("line"), BTreeSet::new()).selected(),
            "line"
        );
        assert_eq!(
            IconSelection::resolve(Some("neon"), installed(&["neon"])).selected(),
            "neon"
        );
        assert_eq!(
            IconSelection::resolve(Some("neon"), BTreeSet::new()).selected(),
            DEFAULT_ICON_SET
        );
        assert_eq!(
            IconSelection::resolve(Some(""), BTreeSet::new()).selected(),
            DEFAULT_ICON_SET
        );
        assert_eq!(
            IconSelection::resolve(None, installed(&["neon"])).selected(),
            DEFAULT_ICON_SET
        );
    }

    #[test]
    fn select_install_delete_transitions() {
        let mut selection = IconSelection::default();
        // Selecting a set that cannot draw resolves to default
        // and reports the effective selection.
        assert_eq!(selection.select("neon"), DEFAULT_ICON_SET);
        selection.mark_installed("neon");
        assert!(selection.can_draw("neon"));
        assert_eq!(selection.select("neon"), "neon");
        // Deleting an unrelated pack keeps the selection;
        // deleting the active downloadable falls back at once.
        selection.mark_deleted("other");
        assert_eq!(selection.selected(), "neon");
        selection.mark_deleted("neon");
        assert_eq!(selection.selected(), DEFAULT_ICON_SET);
        assert!(!selection.can_draw("neon"));
        // A predownloaded set is not deletable: marking it
        // deleted leaves it selected and drawable.
        assert_eq!(selection.select("clay"), "clay");
        selection.mark_deleted("clay");
        assert_eq!(selection.selected(), "clay");
        assert!(selection.can_draw("clay"));
        // Reinstalling after deletion makes it selectable again.
        selection.mark_installed("neon");
        assert_eq!(selection.select("neon"), "neon");
        assert_eq!(selection.installed(), &installed(&["neon"]));
    }

    #[test]
    fn blank_pack_id_names_no_pack() {
        // A corrupt installed set holding a blank id must not
        // make the blank selectable (it would persist an empty
        // selection that draws the default under no name).
        let mut selection = IconSelection::resolve(Some(""), installed(&["", "  "]));
        assert_eq!(selection.selected(), DEFAULT_ICON_SET);
        assert!(!selection.can_draw(""));
        assert!(!selection.can_draw("  "));
        assert_eq!(selection.select(""), DEFAULT_ICON_SET);
        selection.mark_installed(" ");
        assert!(!selection.can_draw(" "));
    }

    #[test]
    fn padded_pack_ids_are_the_same_pack() {
        // Persisted padding must not strand an installed
        // pack on the default, nor store a padded id that
        // later exact lookups miss.
        let mut selection =
            IconSelection::resolve(Some(" neon "), installed(&[" neon ", " ", "neon"]));
        assert_eq!(selection.selected(), "neon");
        assert_eq!(selection.installed(), &installed(&["neon"]));
        assert!(selection.can_draw(" neon "));
        assert_eq!(selection.select(" clay "), "clay");
        selection.mark_installed(" glow ");
        assert_eq!(selection.select("glow"), "glow");
        selection.mark_deleted(" glow ");
        assert_eq!(selection.selected(), DEFAULT_ICON_SET);
        assert!(!selection.can_draw("glow"));
    }
}
