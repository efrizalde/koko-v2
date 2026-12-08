//! Design tokens. Values are filled from the reference-app inventory
//! during M1; the structure (roles, not raw values at call sites) is the
//! contract components code against.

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
}

/// Semantic color roles. Components reference roles; themes supply values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Window background.
    pub background: Color,
    /// Raised surface (sidebar, cards).
    pub surface: Color,
    /// Hairline borders/dividers.
    pub border: Color,
    /// Primary text.
    pub text: Color,
    /// Secondary text.
    pub text_muted: Color,
    /// Accent (selection, focus, primary actions).
    pub accent: Color,
}

/// Spacing scale in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spacing {
    /// 4px step.
    pub xs: u16,
    /// 8px step.
    pub sm: u16,
    /// 12px step.
    pub md: u16,
    /// 16px step.
    pub lg: u16,
    /// 24px step.
    pub xl: u16,
}

/// The full token set for one theme variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tokens {
    /// Colors for this variant.
    pub palette: Palette,
    /// Spacing scale (density variants scale these).
    pub spacing: Spacing,
    /// Corner radius for cards/controls.
    pub radius: u16,
    /// Sidebar width in logical pixels.
    pub sidebar_width: u16,
}

/// Placeholder palettes until the reference inventory lands (M1 task).
/// Structure is final; values are replaced wholesale, never tweaked ad hoc.
pub mod placeholder {
    use super::{Color, Palette, Spacing, Tokens};

    const SPACING: Spacing = Spacing {
        xs: 4,
        sm: 8,
        md: 12,
        lg: 16,
        xl: 24,
    };

    /// Light placeholder.
    pub const LIGHT: Tokens = Tokens {
        palette: Palette {
            background: Color::rgb(0xFF_FF_FF),
            surface: Color::rgb(0xF5_F5_F5),
            border: Color::rgb(0xE0_E0_E0),
            text: Color::rgb(0x11_11_11),
            text_muted: Color::rgb(0x66_66_66),
            accent: Color::rgb(0x25_63_EB),
        },
        spacing: SPACING,
        radius: 8,
        sidebar_width: 260,
    };

    /// Dark placeholder.
    pub const DARK: Tokens = Tokens {
        palette: Palette {
            background: Color::rgb(0x11_11_11),
            surface: Color::rgb(0x1C_1C_1C),
            border: Color::rgb(0x2A_2A_2A),
            text: Color::rgb(0xF5_F5_F5),
            text_muted: Color::rgb(0x99_99_99),
            accent: Color::rgb(0x3B_82_F6),
        },
        spacing: SPACING,
        radius: 8,
        sidebar_width: 260,
    };
}
