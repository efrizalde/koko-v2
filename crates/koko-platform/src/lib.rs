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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_material_matches_the_platform() {
        let expected = if cfg!(target_os = "macos") {
            Material::Vibrancy
        } else if cfg!(target_os = "windows") {
            Material::Mica
        } else {
            Material::Blur
        };
        assert_eq!(preferred_material(), expected);
        // Translucent surfaces never silently degrade to opaque
        // on a platform with a native material.
        assert_ne!(preferred_material(), Material::Solid);
    }

    #[test]
    fn materials_are_distinct_copyable_values() {
        let all = [
            Material::Solid,
            Material::Vibrancy,
            Material::Mica,
            Material::Blur,
        ];
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                assert_eq!(a == b, i == j);
            }
        }
        let copied = all[0];
        assert_eq!(copied, Material::Solid);
    }
}
