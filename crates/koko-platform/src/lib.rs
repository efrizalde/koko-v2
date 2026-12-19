//! OS adapters behind traits.
//!
//! Everything platform-specific — window materials (macOS vibrancy,
//! Windows Mica/Acrylic, backdrop blur), secret storage, notifications,
//! file pickers — lives here behind small traits. `koko-core` and
//! `koko-ui` depend on the traits, never on OS APIs, so material parity
//! differences are implemented and documented in exactly one place.

pub mod interaction;

/// Window backdrop materials the shell can request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    /// Fully opaque surface (fallback everywhere).
    Solid,
    /// macOS vibrancy / translucency.
    Vibrancy,
    /// Windows Mica.
    Mica,
    /// Windows Acrylic / generic backdrop blur.
    Blur,
}

/// The material the current platform offers for translucent surfaces.
pub fn preferred_material() -> Material {
    #[cfg(target_os = "macos")]
    {
        Material::Vibrancy
    }
    #[cfg(target_os = "windows")]
    {
        Material::Mica
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Material::Blur
    }
}
