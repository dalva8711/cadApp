//! How an appearance choice becomes every themed surface (task 2.19), as pure functions so the
//! whole chain is testable without a window.
//!
//! One decision, `dark`, fans out to three consumers that must never disagree (ADR 0007):
//! the shell tokens, the `NativeView` background, and the renderer clear color. The last two
//! come from the same `surface.viewport` token.

use crate::workspace::ThemePref;
use cad_render::Theme as RenderTheme;
use cad_ui::theme::{self, Colors};
use cad_ui::tokens::{Material, Tokens};
use gpui::{Hsla, WindowAppearance};

/// Whether `pref` resolves to a dark theme when the window's effective appearance is
/// `appearance` (only `System` looks at it).
#[must_use]
pub fn resolve_dark(pref: ThemePref, appearance: WindowAppearance) -> bool {
    match pref {
        ThemePref::Light => false,
        ThemePref::Dark => true,
        ThemePref::System => theme::is_dark(appearance),
    }
}

/// The viewport's appearance for a theme: the renderer's theme and the `NativeView` background,
/// both from `surface.viewport`.
#[derive(Clone, Copy, Debug)]
pub struct ViewportLook {
    /// What the render thread clears with.
    pub render: RenderTheme,
    /// What `NativeView::set_background` is given.
    pub background: Hsla,
}

impl ViewportLook {
    #[must_use]
    pub fn new(dark: bool) -> Self {
        let c = Tokens::raw(dark).surface_viewport;
        let clear = [c.r, c.g, c.b];
        Self {
            render: RenderTheme { clear, dark },
            background: theme::rgb8(clear),
        }
    }
}

/// Everything a theme change has to update.
#[derive(Clone, Copy, Debug)]
pub struct ThemeFollow {
    pub dark: bool,
    /// The shell's semantic tokens.
    pub colors: Colors,
    pub viewport: ViewportLook,
}

impl ThemeFollow {
    #[must_use]
    pub fn resolve(pref: ThemePref, appearance: WindowAppearance, material: Material) -> Self {
        Self::for_dark(resolve_dark(pref, appearance), material)
    }

    #[must_use]
    pub fn for_dark(dark: bool, material: Material) -> Self {
        Self {
            dark,
            colors: theme::colors(dark, material),
            viewport: ViewportLook::new(dark),
        }
    }
}

/// The effective value of an OS accessibility flag with a test override: the override wins,
/// otherwise the OS is asked (lazily).
#[must_use]
pub fn effective_flag(forced: Option<bool>, os: impl FnOnce() -> bool) -> bool {
    forced.unwrap_or_else(os)
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPEARANCES: [(WindowAppearance, bool); 4] = [
        (WindowAppearance::Light, false),
        (WindowAppearance::VibrantLight, false),
        (WindowAppearance::Dark, true),
        (WindowAppearance::VibrantDark, true),
    ];

    #[test]
    fn system_follows_the_appearance_and_explicit_prefs_ignore_it() {
        for (appearance, dark) in APPEARANCES {
            assert_eq!(resolve_dark(ThemePref::System, appearance), dark);
            assert!(!resolve_dark(ThemePref::Light, appearance));
            assert!(resolve_dark(ThemePref::Dark, appearance));
        }
    }

    /// The three consumers agree for every pref and appearance, and a switch changes all three.
    #[test]
    fn shell_tokens_native_background_and_clear_color_switch_together() {
        for material in [Material::Translucent, Material::Opaque] {
            let light = ThemeFollow::resolve(ThemePref::System, WindowAppearance::Light, material);
            let dark = ThemeFollow::resolve(ThemePref::System, WindowAppearance::Dark, material);
            assert!(!light.dark && dark.dark);
            // Shell tokens.
            assert_ne!(light.colors.surface_window, dark.colors.surface_window);
            assert_ne!(light.colors.text_primary, dark.colors.text_primary);
            // NativeView background and renderer clear color.
            assert_ne!(light.viewport.background, dark.viewport.background);
            assert_ne!(light.viewport.render.clear, dark.viewport.render.clear);
            assert_eq!(light.viewport.render, RenderTheme::LIGHT);
            assert_eq!(dark.viewport.render, RenderTheme::DARK);
            for f in [light, dark] {
                // Same source: the background is the clear color, which is `surface.viewport`.
                assert_eq!(f.viewport.background, theme::rgb8(f.viewport.render.clear));
                assert_eq!(f.viewport.render.dark, f.dark);
                assert_eq!(f.colors.surface_viewport, f.viewport.background);
            }
        }
    }

    #[test]
    fn forced_flag_wins_over_the_os() {
        assert!(effective_flag(Some(true), || false));
        assert!(!effective_flag(Some(false), || true));
        assert!(effective_flag(None, || true));
        assert!(!effective_flag(None, || false));
        // The OS is not asked when forced.
        assert!(effective_flag(Some(true), || unreachable!("not consulted")));
    }
}
