//! The caller-supplied appearance of the viewport.

/// Viewport appearance. The renderer never reads the OS theme itself: the shell passes the colors
/// it resolved from its own semantic tokens (`docs/specs/design-system.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// Background (clear) color, sRGB. Must equal the native view's background so a live resize
    /// shows a matching color instead of a hole.
    pub clear: [u8; 3],
    /// Selects the model's material and light balance, tuned for dark or light backgrounds.
    pub dark: bool,
}

impl Theme {
    /// A calm light theme, matching the shell's light viewport background.
    pub const LIGHT: Self = Self {
        clear: [0xee, 0xef, 0xf2],
        dark: false,
    };
    /// A calm dark theme, matching the shell's dark viewport background.
    pub const DARK: Self = Self {
        clear: [0x23, 0x24, 0x28],
        dark: true,
    };

    /// The clear color as linear-light RGB, for writing into an sRGB-format render target.
    #[must_use]
    pub fn clear_linear(&self) -> [f32; 3] {
        self.clear.map(|c| srgb_to_linear(f32::from(c) / 255.0))
    }
}

/// sRGB electro-optical transfer function.
#[must_use]
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_endpoints_and_midpoint() {
        assert!(srgb_to_linear(0.0).abs() < 1.0e-7);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1.0e-6);
        assert!((srgb_to_linear(0.5) - 0.214).abs() < 1.0e-3);
    }

    #[test]
    fn themes_differ() {
        assert_ne!(Theme::LIGHT.clear, Theme::DARK.clear);
    }
}
