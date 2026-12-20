//! Design tokens transcribed from the reference app's resolved theme.
//!
//! Values come from executing the reference theme builder and recording
//! resolved colors (not seed guesses); the capture record lives in
//! `parity/shell/LOG.md`. Two accent systems coexist by design and both
//! are reproduced: the lime/olive brand accent (links, content
//! selection) and the blue control accent (interactive control state).
//!
//! Neutral fills are ink-alpha composites (bone/carbon at 2.6–12%), never
//! solid grays, so they composite identically over glass materials.

/// An sRGB color with alpha, channels in `0..=255`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha (255 = opaque).
    pub a: u8,
}

impl Color {
    /// Opaque color from a `0xRRGGBB` literal.
    pub const fn rgb(hex: u32) -> Self {
        let [_, r, g, b] = hex.to_be_bytes();
        Self { r, g, b, a: 255 }
    }

    /// Color from explicit channels.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Relative luminance (0.0–1.0), for contrast assertions in tests.
    pub fn luminance(self) -> f64 {
        (0.2126 * f64::from(self.r) + 0.7152 * f64::from(self.g) + 0.0722 * f64::from(self.b))
            / 255.0
    }
}

/// Semantic color roles. Components reference roles; themes supply values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Window frame: titlebar, rail, gutters.
    pub frame: Color,
    /// Sidebar/panel surface inside the workspace card.
    pub sidebar: Color,
    /// Content surface (transcript area).
    pub content: Color,
    /// Under-surface (window background behind the card).
    pub surface_under: Color,
    /// Card/panel fill (`--card`).
    pub panel: Color,
    /// Popover/menu fill.
    pub popover: Color,
    /// Composer fill.
    pub composer: Color,
    /// Primary text.
    pub text: Color,
    /// Secondary text.
    pub text_secondary: Color,
    /// Tertiary text (disabled, placeholders' quieter sibling).
    pub text_tertiary: Color,
    /// Hairline borders/dividers.
    pub border: Color,
    /// List hover fill.
    pub hover: Color,
    /// List selected fill.
    pub selected: Color,
    /// Workspace-card edge (0.6px stroke).
    pub card_edge: Color,
    /// Brand accent: links, content selection (lime dark / olive light).
    pub accent: Color,
    /// Control accent: interactive state (blue family).
    pub control_accent: Color,
    /// Control accent foreground (text/icons on tinted fills).
    pub control_accent_fg: Color,
    /// Focus ring color (drawn 2px outside the shape).
    pub focus_ring: Color,
    /// Primary button fill (solid bone/carbon).
    pub button_primary: Color,
    /// Text on primary buttons.
    pub button_primary_text: Color,
    /// Success.
    pub green: Color,
    /// Danger/error.
    pub red: Color,
    /// Warning.
    pub warning: Color,
}

/// Spacing scale (4pt grid), logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spacing {
    /// 2px.
    pub xxs: u16,
    /// 4px.
    pub xs: u16,
    /// 6px.
    pub sm: u16,
    /// 8px.
    pub md: u16,
    /// 12px.
    pub lg: u16,
    /// 16px.
    pub xl: u16,
    /// 20px.
    pub xxl: u16,
    /// 24px.
    pub huge: u16,
    /// 32px.
    pub max: u16,
}

/// Corner radii scale, logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radii {
    /// 5px (checks, kbd).
    pub xs: u16,
    /// 8px.
    pub sm: u16,
    /// 9px (fields).
    pub md: u16,
    /// 11px.
    pub lg: u16,
    /// 13px.
    pub xl: u16,
    /// Workspace card radius: 12px.
    pub card: u16,
    /// Banner/popover radius: 10px.
    pub popover: u16,
    /// Fully rounded.
    pub pill: u16,
}

/// Shell geometry: the fixed chrome dimensions of the reference shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellGeometry {
    /// Title bar height: 46px.
    pub titlebar_height: u16,
    /// Nav rail width: 52px.
    pub rail_width: u16,
    /// Sidebar default width: 256px.
    pub sidebar_width: u16,
    /// Sidebar minimum width: 208px.
    pub sidebar_min: u16,
    /// Sidebar maximum width: 480px.
    pub sidebar_max: u16,
    /// Workspace-card inset from the window's right/bottom edges: 8px.
    pub card_inset: u16,
    /// Minimum window width: 900px (scaled by zoom).
    pub window_min_width: u16,
    /// Minimum window height: 600px (scaled by zoom).
    pub window_min_height: u16,
    /// Sidebar row height: 28px.
    pub sidebar_row_height: u16,
    /// Chrome control size: 28px squares, 16px glyphs.
    pub chrome_control: u16,
}

/// Typography: Geist variable for UI, Geist Mono for code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typography {
    /// UI font family.
    pub ui_family: &'static str,
    /// Code/mono font family.
    pub mono_family: &'static str,
    /// Base UI size: 14px.
    pub base_size: u16,
    /// Small control text: 12px.
    pub control_sm: u16,
    /// Medium control text: 13px.
    pub control_md: u16,
    /// Large control text: 14px.
    pub control_lg: u16,
}

/// The full token set for one theme variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tokens {
    /// Colors for this variant.
    pub palette: Palette,
    /// Spacing scale.
    pub spacing: Spacing,
    /// Radii scale.
    pub radii: Radii,
    /// Shell geometry (theme-invariant).
    pub shell: ShellGeometry,
    /// Typography (theme-invariant).
    pub typography: Typography,
}

const SPACING: Spacing = Spacing {
    xxs: 2,
    xs: 4,
    sm: 6,
    md: 8,
    lg: 12,
    xl: 16,
    xxl: 20,
    huge: 24,
    max: 32,
};
const RADII: Radii = Radii {
    xs: 5,
    sm: 8,
    md: 9,
    lg: 11,
    xl: 13,
    card: 12,
    popover: 10,
    pill: 999,
};
const SHELL: ShellGeometry = ShellGeometry {
    titlebar_height: 46,
    rail_width: 52,
    sidebar_width: 256,
    sidebar_min: 208,
    sidebar_max: 480,
    card_inset: 8,
    window_min_width: 900,
    window_min_height: 600,
    sidebar_row_height: 28,
    chrome_control: 28,
};
const TYPE: Typography = Typography {
    ui_family: "Geist",
    mono_family: "Geist Mono",
    base_size: 14,
    control_sm: 12,
    control_md: 13,
    control_lg: 14,
};

/// Dark theme, resolved from the reference theme builder.
pub const DARK: Tokens = Tokens {
    palette: Palette {
        frame: Color::rgb(0x2A_2A_2A),
        sidebar: Color::rgb(0x1E_1E_1E),
        content: Color::rgb(0x15_15_15),
        surface_under: Color::rgb(0x14_14_14),
        panel: Color::rgb(0x17_17_17),
        popover: Color::rgb(0x2E_2E_2E),
        composer: Color::rgb(0x2A_2A_2A),
        text: Color::rgb(0xF1_F0_EA),
        text_secondary: Color::rgba(241, 240, 234, 158),
        text_tertiary: Color::rgba(241, 240, 234, 84),
        border: Color::rgba(241, 240, 234, 18),
        hover: Color::rgba(241, 240, 234, 10),
        selected: Color::rgba(241, 240, 234, 7),
        card_edge: Color::rgba(255, 255, 255, 20),
        accent: Color::rgb(0xE0_F9_AA),
        control_accent: Color::rgb(0x33_86_D6),
        control_accent_fg: Color::rgb(0x8C_C1_F4),
        focus_ring: Color::rgba(51, 134, 214, 217),
        button_primary: Color::rgb(0xF1_F0_EA),
        button_primary_text: Color::rgb(0x15_15_15),
        green: Color::rgb(0x40_C9_77),
        red: Color::rgb(0xFA_42_3E),
        warning: Color::rgb(0xF5_B4_4A),
    },
    spacing: SPACING,
    radii: RADII,
    shell: SHELL,
    typography: TYPE,
};

/// Light theme, resolved from the reference theme builder.
pub const LIGHT: Tokens = Tokens {
    palette: Palette {
        frame: Color::rgb(0xDE_DD_D7),
        sidebar: Color::rgb(0xE7_E6_E1),
        content: Color::rgb(0xF1_F0_EA),
        surface_under: Color::rgb(0xF1_F0_EA),
        panel: Color::rgb(0xF3_F3_EE),
        popover: Color::rgb(0xF2_F1_EC),
        composer: Color::rgba(242, 241, 235, 220),
        text: Color::rgb(0x15_15_15),
        text_secondary: Color::rgba(21, 21, 21, 152),
        text_tertiary: Color::rgba(21, 21, 21, 101),
        border: Color::rgba(21, 21, 21, 18),
        hover: Color::rgba(21, 21, 21, 10),
        selected: Color::rgba(21, 21, 21, 10),
        card_edge: Color::rgba(0, 0, 0, 26),
        accent: Color::rgb(0x52_6D_28),
        control_accent: Color::rgb(0x01_69_CC),
        control_accent_fg: Color::rgb(0x01_60_BD),
        focus_ring: Color::rgba(1, 105, 204, 217),
        button_primary: Color::rgb(0x15_15_15),
        button_primary_text: Color::rgb(0xF1_F0_EA),
        green: Color::rgb(0x00_A2_40),
        red: Color::rgb(0xBA_26_23),
        warning: Color::rgb(0xD9_77_06),
    },
    spacing: SPACING,
    radii: RADII,
    shell: SHELL,
    typography: TYPE,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_frame_is_lighter_than_content() {
        // The workspace card reads inset into the frame in both themes.
        assert!(DARK.palette.frame.luminance() > DARK.palette.sidebar.luminance());
        assert!(DARK.palette.sidebar.luminance() > DARK.palette.content.luminance());
        assert!(LIGHT.palette.frame.luminance() < LIGHT.palette.sidebar.luminance());
        assert!(LIGHT.palette.sidebar.luminance() < LIGHT.palette.content.luminance());
    }

    #[test]
    fn shell_geometry_matches_reference() {
        assert_eq!(DARK.shell.titlebar_height, 46);
        assert_eq!(DARK.shell.rail_width, 52);
        assert_eq!(DARK.shell.sidebar_width, 256);
        assert_eq!(DARK.radii.card, 12);
    }

    #[test]
    fn both_accent_systems_present() {
        assert_ne!(DARK.palette.accent, DARK.palette.control_accent);
        assert_ne!(LIGHT.palette.accent, LIGHT.palette.control_accent);
    }

    #[test]
    fn color_rgb_extracts_channels_and_is_opaque() {
        let c = Color::rgb(0x12_34_56);
        assert_eq!((c.r, c.g, c.b, c.a), (0x12, 0x34, 0x56, 255));
        // Bits above the low 24 are ignored, not treated as alpha.
        assert_eq!(Color::rgb(0xFF_12_34_56), c);
        assert_eq!(Color::rgb(0), Color::rgba(0, 0, 0, 255));
        assert_eq!(Color::rgba(1, 2, 3, 4).a, 4);
    }

    #[test]
    fn luminance_endpoints_and_channel_weights() {
        assert!(Color::rgb(0x00_00_00).luminance().abs() < f64::EPSILON);
        assert!((Color::rgb(0xFF_FF_FF).luminance() - 1.0).abs() < 1e-9);
        // Green dominates, then red, then blue (Rec. 709 weights).
        let red = Color::rgb(0xFF_00_00).luminance();
        let green = Color::rgb(0x00_FF_00).luminance();
        let blue = Color::rgb(0x00_00_FF).luminance();
        assert!(green > red && red > blue);
        assert!((red + green + blue - 1.0).abs() < 1e-9);
        // Alpha does not affect luminance.
        assert_eq!(
            Color::rgba(10, 20, 30, 0).luminance(),
            Color::rgba(10, 20, 30, 255).luminance()
        );
    }

    #[test]
    fn themes_share_geometry_and_invert_text() {
        assert_eq!(DARK.spacing, LIGHT.spacing);
        assert_eq!(DARK.radii, LIGHT.radii);
        assert_eq!(DARK.shell, LIGHT.shell);
        assert_eq!(DARK.typography, LIGHT.typography);
        // Primary button is the inverse of the content surface text.
        assert_eq!(DARK.palette.button_primary, DARK.palette.text);
        assert_eq!(LIGHT.palette.button_primary, LIGHT.palette.text);
        assert_eq!(DARK.palette.button_primary_text, LIGHT.palette.text);
        assert_eq!(LIGHT.palette.button_primary_text, DARK.palette.text);
        assert!(DARK.palette.text.luminance() > DARK.palette.content.luminance());
        assert!(LIGHT.palette.text.luminance() < LIGHT.palette.content.luminance());
    }

    #[test]
    fn scales_are_monotonic_and_fills_are_translucent() {
        let s = DARK.spacing;
        assert!(s.xxs < s.xs && s.xs < s.sm && s.sm < s.md && s.md < s.lg);
        assert!(s.lg < s.xl && s.xl < s.xxl && s.xxl < s.huge && s.huge < s.max);
        let r = DARK.radii;
        assert!(r.xs < r.sm && r.sm < r.md && r.md < r.lg && r.lg < r.xl);
        assert!(r.popover < r.card && r.card < r.xl && r.pill > r.xl);
        // Neutral fills are ink-alpha composites, never solid.
        for palette in [DARK.palette, LIGHT.palette] {
            assert!(palette.hover.a < 255 && palette.selected.a < 255);
            assert!(palette.border.a < 255 && palette.card_edge.a < 255);
            assert!(palette.text_secondary.a > palette.text_tertiary.a);
            assert_eq!(palette.text.a, 255);
        }
        let shell = DARK.shell;
        assert!(shell.sidebar_min < shell.sidebar_width);
        assert!(shell.sidebar_width < shell.sidebar_max);
    }

    #[test]
    fn semantic_colors_are_distinct_and_focus_ring_translucent() {
        for palette in [DARK.palette, LIGHT.palette] {
            // Success/danger/warning must never collapse into
            // one another or into the accents.
            let semantic = [palette.green, palette.red, palette.warning];
            for (i, a) in semantic.iter().enumerate() {
                for (j, b) in semantic.iter().enumerate() {
                    assert_eq!(a == b, i == j);
                }
                assert_ne!(*a, palette.accent);
                assert_ne!(*a, palette.control_accent);
                assert_eq!(a.a, 255, "semantic fills are opaque");
            }
            // The focus ring is a translucent control-accent
            // wash, not a solid outline.
            assert!(palette.focus_ring.a < 255);
            assert_eq!(
                (
                    palette.focus_ring.r,
                    palette.focus_ring.g,
                    palette.focus_ring.b
                ),
                (
                    palette.control_accent.r,
                    palette.control_accent.g,
                    palette.control_accent.b
                )
            );
        }
        // The light composer is a translucent fill over the
        // content surface; the dark one is solid.
        assert_eq!(LIGHT.palette.composer.a, 220);
        assert_eq!(DARK.palette.composer.a, 255);
    }
}
