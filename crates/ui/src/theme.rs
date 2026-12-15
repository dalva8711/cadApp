//! Maps the semantic tokens onto GPUI and gpui-component's `Theme`, in one place (ADR 0007).
//!
//! The component library is reached through [`crate::widgets`], which stays the only module that
//! names `gpui_component`.

use gpui::{WindowAppearance, px};

use crate::tokens::{Material, Tokens};
use crate::widgets::component::{ActiveTheme as _, Theme, ThemeMode};

/// Whether a window appearance is a dark one (`Dark` or `VibrantDark`).
#[must_use]
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Switch the component library between light and dark and retune it toward macOS (system font,
/// 13 pt, softer radii, the semantic tokens' accent and separators).
pub fn apply_theme<V: 'static>(
    dark: bool,
    material: Material,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<V>,
) {
    let tokens = Tokens::get(dark, material);
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        Some(window),
        cx,
    );
    Theme::update(cx, |t| {
        t.font_family = ".SystemUIFont".into();
        t.font_size = px(13.);
        t.radius = px(6.);
        t.radius_lg = px(10.);
        t.shadow = false;
        // Root paints this behind the whole window: transparent while translucent so the blur
        // shows through the sidebar and toolbar, `surface.window` when opaque.
        t.colors.background = tokens.window;
        t.colors.primary = tokens.accent;
        t.colors.ring = tokens.accent.opacity(0.5);
        t.colors.border = tokens.separator;
        t.colors.foreground = tokens.text;
        t.colors.muted_foreground = tokens.text_secondary;
        t.colors.accent = tokens.hover;
        t.colors.accent_foreground = tokens.text;
    });
}

/// The window background color the component theme currently paints (SELFTEST reads it).
#[must_use]
pub fn window_background(cx: &gpui::App) -> gpui::Hsla {
    cx.theme().colors.background
}

#[cfg(test)]
mod tests {
    use super::is_dark;
    use gpui::WindowAppearance;

    #[test]
    fn is_dark_matches_both_dark_appearances_only() {
        assert!(is_dark(WindowAppearance::Dark));
        assert!(is_dark(WindowAppearance::VibrantDark));
        assert!(!is_dark(WindowAppearance::Light));
        assert!(!is_dark(WindowAppearance::VibrantLight));
    }
}
