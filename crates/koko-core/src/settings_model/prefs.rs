//! Client-local preferences: theme, window material, zoom,
//! transcript density, and the notes home. These never leave
//! this machine.

/// Theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    /// Follow the system.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// The operating system's current appearance, which
/// [`ThemePreference::System`] follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemTheme {
    /// System is in light mode.
    Light,
    /// System is in dark mode.
    Dark,
}

impl ThemePreference {
    /// Settings card label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Onboarding card label.
    #[must_use]
    pub fn onboarding_label(self) -> &'static str {
        match self {
            Self::System => "Match system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Whether the dark variant is active.
    #[must_use]
    pub fn is_dark(self, system: SystemTheme) -> bool {
        match self {
            Self::System => system == SystemTheme::Dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

/// Window material family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaterialKind {
    /// Opaque window.
    Solid,
    /// Translucent window over the desktop.
    #[default]
    Translucent,
}

/// What the compositor can do (drives material defaults).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialPlatform {
    /// macOS vibrancy + blur.
    MacOs,
    /// Windows DWM (Mica/Acrylic).
    Windows,
    /// Linux with a blur-capable compositor.
    LinuxBlur,
    /// Linux without blur (sharp translucency).
    LinuxSharp,
    /// No translucency available.
    None,
}

impl MaterialPlatform {
    /// Whether translucency can render at all.
    #[must_use]
    pub fn supports_translucency(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Backdrop label for the Advanced summary, when one applies.
    #[must_use]
    pub fn backdrop_label(self) -> Option<&'static str> {
        match self {
            Self::MacOs | Self::LinuxBlur => Some("Blur"),
            Self::Windows => Some("Mica"),
            Self::LinuxSharp | Self::None => None,
        }
    }
}

/// Which theme variant a [`VariantMaterial`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialVariant {
    /// The dark variant.
    Dark,
    /// The light variant.
    Light,
}

/// How far window translucency reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslucencyScope {
    /// Only the sidebar is translucent.
    SidebarOnly,
    /// The whole window is translucent.
    WholeWindow,
}

/// Material settings for one theme variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VariantMaterial {
    /// Solid or translucent.
    pub material: MaterialKind,
    /// Sidebar opacity percent.
    pub sidebar_opacity: u8,
    /// Content opacity percent (100 = sidebar-only).
    pub content_opacity: u8,
    /// Remembered content opacity for leaving sidebar-only.
    pub last_content_opacity: u8,
    /// Blur radius, when the platform blurs.
    pub blur: Option<u8>,
    /// Floating-surface opacity percent (None = variant default).
    pub surface_opacity: Option<u8>,
}

impl VariantMaterial {
    /// Platform defaults for a variant.
    #[must_use]
    pub fn defaults(_variant: MaterialVariant, platform: MaterialPlatform) -> Self {
        let sharp = matches!(platform, MaterialPlatform::LinuxSharp);
        Self {
            material: if matches!(
                platform,
                MaterialPlatform::LinuxSharp | MaterialPlatform::None
            ) {
                MaterialKind::Solid
            } else {
                MaterialKind::Translucent
            },
            sidebar_opacity: if sharp { 97 } else { 90 },
            content_opacity: 100,
            last_content_opacity: 85,
            blur: match platform {
                MaterialPlatform::MacOs | MaterialPlatform::LinuxBlur => Some(64),
                _ => None,
            },
            surface_opacity: if sharp { Some(95) } else { None },
        }
    }

    /// Effective surface opacity (variant default applied).
    #[must_use]
    pub fn effective_surface_opacity(
        &self,
        variant: MaterialVariant,
        platform: MaterialPlatform,
    ) -> u8 {
        self.surface_opacity.map_or(
            if matches!(platform, MaterialPlatform::LinuxSharp) {
                95
            } else if variant == MaterialVariant::Dark {
                55
            } else {
                70
            },
            |opacity| opacity.min(100),
        )
    }

    /// Whether only the sidebar is translucent.
    #[must_use]
    pub fn sidebar_only(&self) -> bool {
        self.material == MaterialKind::Translucent && self.content_opacity >= 100
    }

    /// Turns sidebar-only on or off, remembering the content
    /// opacity it replaces.
    pub fn set_sidebar_only(&mut self, scope: TranslucencyScope) {
        if scope == TranslucencyScope::SidebarOnly {
            if self.content_opacity < 100 {
                self.last_content_opacity = self.content_opacity;
            }
            self.content_opacity = 100;
        } else {
            self.content_opacity = self.last_content_opacity.min(99);
        }
    }

    /// Advanced summary line.
    #[must_use]
    pub fn summary(&self, variant: MaterialVariant, platform: MaterialPlatform) -> String {
        let mut out = format!(
            "Sidebar {}% \u{b7} Content {}% \u{b7} Surface {}%",
            self.sidebar_opacity.min(100),
            self.content_opacity.min(100),
            self.effective_surface_opacity(variant, platform)
        );
        if let (Some(label), Some(blur)) = (platform.backdrop_label(), self.blur) {
            use std::fmt::Write as _;
            let _ = write!(out, " \u{b7} {label} {blur}");
        } else if let Some(label) = platform.backdrop_label() {
            use std::fmt::Write as _;
            let _ = write!(out, " \u{b7} {label}");
        }
        out
    }

    /// Resets the Advanced sliders to platform defaults.
    pub fn reset_advanced(&mut self, variant: MaterialVariant, platform: MaterialPlatform) {
        let defaults = Self::defaults(variant, platform);
        self.sidebar_opacity = defaults.sidebar_opacity;
        self.content_opacity = defaults.content_opacity;
        self.last_content_opacity = defaults.last_content_opacity;
        self.blur = defaults.blur;
        self.surface_opacity = defaults.surface_opacity;
    }
}

/// The three window looks onboarding offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowChoice {
    /// Opaque.
    Solid,
    /// Translucent sidebar only.
    TranslucentSidebar,
    /// Translucent everywhere.
    FullTranslucency,
}

impl WindowChoice {
    /// Card label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::TranslucentSidebar => "Translucent sidebar",
            Self::FullTranslucency => "Full translucency",
        }
    }

    /// Card caption.
    #[must_use]
    pub fn caption(self) -> &'static str {
        match self {
            Self::Solid => "Opaque everywhere.",
            Self::TranslucentSidebar => "The sidebar lets the desktop show through.",
            Self::FullTranslucency => "The whole window lets the desktop show through.",
        }
    }

    /// Choices offered on a platform (none when material is unavailable).
    #[must_use]
    pub fn offered(platform: MaterialPlatform) -> Vec<Self> {
        if platform.supports_translucency() {
            vec![
                Self::Solid,
                Self::TranslucentSidebar,
                Self::FullTranslucency,
            ]
        } else {
            Vec::new()
        }
    }

    /// Applies the choice to a variant's material.
    pub fn apply(
        self,
        material: &mut VariantMaterial,
        variant: MaterialVariant,
        platform: MaterialPlatform,
    ) {
        match self {
            Self::Solid => material.material = MaterialKind::Solid,
            Self::TranslucentSidebar => {
                *material = VariantMaterial::defaults(variant, platform);
                material.material = MaterialKind::Translucent;
                material.set_sidebar_only(TranslucencyScope::SidebarOnly);
            }
            Self::FullTranslucency => {
                material.material = MaterialKind::Translucent;
                material.sidebar_opacity = 85;
                material.content_opacity = 85;
                material.last_content_opacity = 85;
                material.surface_opacity = Some(60);
                if matches!(
                    platform,
                    MaterialPlatform::MacOs | MaterialPlatform::LinuxBlur
                ) {
                    material.blur = Some(64);
                }
            }
        }
    }
}

/// Interface zoom steps.
pub const ZOOM_STEPS: [f64; 8] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// `125%`-style label for a zoom step.
#[must_use]
pub fn zoom_label(step: f64) -> String {
    // A corrupt persisted zoom labels as the step it snaps
    // to (set_zoom's rule), never "NaN%" / "inf%".
    if !step.is_finite() || step <= 0.0 {
        return format!("{:.0}%", ZOOM_STEPS[nearest_zoom_index(step)] * 100.0);
    }
    format!("{:.0}%", step * 100.0)
}

/// Index of the step nearest `zoom`.
#[must_use]
pub fn nearest_zoom_index(zoom: f64) -> usize {
    if zoom.is_nan() {
        // A corrupt persisted zoom lands on actual size, not
        // whichever step NaN comparisons happen to pick.
        return 2;
    }
    if zoom == f64::INFINITY {
        return ZOOM_STEPS.len() - 1;
    }
    if zoom == f64::NEG_INFINITY {
        return 0;
    }
    ZOOM_STEPS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - zoom).abs().total_cmp(&(b.1 - zoom).abs()))
        .map_or(2, |(index, _)| index)
}

/// Whether a zoom step fits a display: the scaled minimum
/// window width must fit the display width.
#[must_use]
pub fn zoom_step_fits(step: f64, display_width_px: f64, min_window_width_px: f64) -> bool {
    // Corrupt dimensions fit nothing (max_fitting_zoom then
    // falls back to the smallest step), instead of a
    // negative minimum making every step "fit".
    step.is_finite()
        && step > 0.0
        && display_width_px.is_finite()
        && display_width_px > 0.0
        && min_window_width_px.is_finite()
        && min_window_width_px > 0.0
        && step * min_window_width_px <= display_width_px
}

/// Largest step that fits the display.
#[must_use]
pub fn max_fitting_zoom(display_width_px: f64, min_window_width_px: f64) -> f64 {
    ZOOM_STEPS
        .iter()
        .copied()
        .rfind(|step| zoom_step_fits(*step, display_width_px, min_window_width_px))
        .unwrap_or(ZOOM_STEPS[0])
}

/// Line shown when the current zoom is the largest that fits.
pub const ZOOM_FIT_LINE: &str = "Larger sizes don\u{2019}t fit this display.";

/// How much tool activity the transcript shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TranscriptDensity {
    /// Everything.
    #[default]
    All,
    /// Hide successful tool calls.
    HideSuccessful,
    /// Hide all tool calls.
    HideAll,
    /// Only messages and requests.
    Minimal,
}

/// Suffix shared by every density description.
pub const DENSITY_SUFFIX: &str =
    " Approvals, questions, and errors always show, and Find reveals hidden content.";

impl TranscriptDensity {
    /// All options, in picker order.
    pub const ALL: [Self; 4] = [
        Self::All,
        Self::HideSuccessful,
        Self::HideAll,
        Self::Minimal,
    ];

    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::HideSuccessful => "Hide successful",
            Self::HideAll => "Hide all",
            Self::Minimal => "Minimal",
        }
    }

    /// Option description (suffix included).
    #[must_use]
    pub fn description(self) -> String {
        let base = match self {
            Self::All => "Show every tool call and result.",
            Self::HideSuccessful => "Hide tool calls that succeeded; failures stay visible.",
            Self::HideAll => "Hide tool calls entirely; fold them into the work summary.",
            Self::Minimal => "Show only messages, requests, and errors.",
        };
        format!("{base}{DENSITY_SUFFIX}")
    }
}

/// Where global notes live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlobalNotesHome {
    /// One shared home.
    #[default]
    Shared,
    /// A separate home per machine.
    Separate,
}

impl GlobalNotesHome {
    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "Shared",
            Self::Separate => "Separate",
        }
    }
}

/// Preferences stored on this machine only.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalPrefs {
    /// Theme preference.
    pub theme: ThemePreference,
    /// Dark variant materials.
    pub dark_material: VariantMaterial,
    /// Light variant materials.
    pub light_material: VariantMaterial,
    /// Interface zoom (one of [`ZOOM_STEPS`]).
    pub ui_zoom: f64,
    /// Transcript density.
    pub transcript_density: TranscriptDensity,
    /// Ask before closing while threads work.
    pub ask_before_close: bool,
    /// Wrap long lines in file views.
    pub file_wrap: bool,
    /// Editor for files (None = system default).
    pub file_editor: Option<String>,
    /// Onboarding finished on this machine.
    pub onboarding_completed: bool,
    /// Global notes home.
    pub global_notes_home: GlobalNotesHome,
}

impl LocalPrefs {
    /// Defaults for a platform.
    #[must_use]
    pub fn defaults(platform: MaterialPlatform) -> Self {
        Self {
            theme: ThemePreference::System,
            dark_material: VariantMaterial::defaults(MaterialVariant::Dark, platform),
            light_material: VariantMaterial::defaults(MaterialVariant::Light, platform),
            ui_zoom: 1.0,
            transcript_density: TranscriptDensity::All,
            ask_before_close: true,
            file_wrap: true,
            file_editor: None,
            onboarding_completed: false,
            global_notes_home: GlobalNotesHome::Shared,
        }
    }

    /// The active variant's material.
    #[must_use]
    pub fn active_material(&self, system: SystemTheme) -> &VariantMaterial {
        if self.theme.is_dark(system) {
            &self.dark_material
        } else {
            &self.light_material
        }
    }

    /// Sets the zoom to the nearest step.
    pub fn set_zoom(&mut self, zoom: f64) {
        self.ui_zoom = ZOOM_STEPS[nearest_zoom_index(zoom)];
    }

    /// Whether the Actual size button shows.
    #[must_use]
    pub fn show_actual_size(&self) -> bool {
        // A corrupt zoom is not actual size; NaN comparisons
        // alone would hide the button that fixes it.
        !self.ui_zoom.is_finite() || (self.ui_zoom - 1.0).abs() > f64::EPSILON
    }
}

impl Default for LocalPrefs {
    fn default() -> Self {
        Self::defaults(MaterialPlatform::MacOs)
    }
}
