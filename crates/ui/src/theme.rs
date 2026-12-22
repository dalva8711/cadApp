//! Maps the semantic tokens onto GPUI and gpui-component's `Theme`, in one place (ADR 0007).
//!
//! The component library is reached through [`crate::widgets`], which stays the only module that
//! names `gpui_component`.

use std::sync::{Arc, LazyLock};

use gpui::{Hsla, Rgba as GpuiRgba, WindowAppearance, px};

use crate::tokens::{self, Material, Rgba};
use crate::widgets::component::ThemeColor;
use crate::widgets::component::{ActiveTheme as _, Theme, ThemeMode};

/// The semantic tokens as GPUI colors: [`tokens::Tokens`] with every value converted.
pub type Colors = tokens::Tokens<Hsla>;

/// Convert a pure-data token color to a GPUI color.
#[must_use]
pub fn hsla(c: Rgba) -> Hsla {
    GpuiRgba {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: f32::from(c.a) / 255.0,
    }
    .into()
}

/// An opaque GPUI color from 8-bit sRGB channels, for values that arrive as bytes from another
/// token consumer (the renderer clear color). Screens still take colors from [`colors`].
#[must_use]
pub fn rgb8([r, g, b]: [u8; 3]) -> Hsla {
    hsla(Rgba::rgb(
        (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
    ))
}

/// The GPUI colors a screen draws with for an appearance and material.
#[must_use]
pub fn colors(dark: bool, material: Material) -> Colors {
    tokens::Tokens::resolve(dark, material).map(hsla)
}

/// Whether a window appearance is a dark one (`Dark` or `VibrantDark`).
#[must_use]
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Switch the component library between light and dark and retune it toward macOS (system font,
/// 13 pt, softer radii, the semantic tokens). This is the one place tokens meet `Theme`.
pub fn apply_theme<V: 'static>(
    dark: bool,
    material: Material,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<V>,
) {
    apply_theme_colors(dark, material, colors(dark, material), window, cx);
}

/// [`apply_theme`] with the semantic colors already resolved by the caller, so one resolution
/// feeds every themed surface (`cad-app`'s `ThemeFollow`).
pub fn apply_theme_colors<V: 'static>(
    dark: bool,
    material: Material,
    c: Colors,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<V>,
) {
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
        t.font_size = px(tokens::TYPE_BODY.size);
        t.radius = px(tokens::RADIUS_CONTROL);
        t.radius_lg = px(tokens::RADIUS_CARD);
        t.shadow = false;
        // Our own focus ring (spec section 9) replaces gpui-component's.
        t.focus_ring = false;
        map_colors(&mut t.colors, &c, material == Material::Translucent);
    });
}

/// Map the semantic tokens onto every gpui-component color a component reads. `translucent`
/// makes the root background transparent so the window blur shows through the sidebar and toolbar.
pub fn map_colors(k: &mut ThemeColor, c: &Colors, translucent: bool) {
    k.background = if translucent {
        Hsla::transparent_black()
    } else {
        c.surface_window
    };
    k.foreground = c.text_primary;
    k.muted = c.control_fill;
    k.muted_foreground = c.text_secondary;
    k.border = c.border_hairline;
    k.input = c.border_control;
    k.ring = c.border_focus;
    k.caret = c.text_primary;
    k.drag_border = c.border_focus;
    k.primary = c.accent_default;
    k.primary_hover = c.accent_hover;
    k.primary_active = c.accent_pressed;
    k.primary_foreground = c.text_on_accent;
    k.button_primary = c.accent_default;
    k.button_primary_hover = c.accent_hover;
    k.button_primary_active = c.accent_pressed;
    k.button_primary_foreground = c.text_on_accent;
    k.secondary = c.control_fill;
    k.secondary_hover = c.control_hover;
    k.secondary_active = c.control_pressed;
    k.secondary_foreground = c.text_secondary;
    k.button = c.control_fill;
    k.button_hover = c.control_hover;
    k.button_active = c.control_pressed;
    k.button_foreground = c.text_primary;
    k.button_secondary = c.control_fill;
    k.button_secondary_hover = c.control_hover;
    k.button_secondary_active = c.control_pressed;
    k.button_secondary_foreground = c.text_secondary;
    k.accent = c.control_hover;
    k.accent_foreground = c.text_primary;
    k.selection = c.accent_subtle;
    k.list_active = c.accent_subtle;
    k.list_active_border = c.accent_default;
    k.list_hover = c.control_hover;
    k.link = c.accent_text;
    k.popover = c.surface_overlay;
    k.popover_foreground = c.text_primary;
    k.switch = c.control_fill;
    k.switch_thumb = c.text_on_accent;
    k.slider_bar = c.accent_default;
    k.slider_thumb = c.text_on_accent;
    k.progress_bar = c.accent_default;
    k.tab_active = c.control_selected;
    k.tab_active_foreground = c.text_primary;
    k.tab_foreground = c.text_secondary;
    k.sidebar = c.surface_sidebar;
    k.sidebar_foreground = c.text_primary;
    k.sidebar_border = c.border_hairline;
    k.sidebar_accent = c.accent_subtle;
    k.sidebar_accent_foreground = c.text_primary;
    k.sidebar_primary = c.accent_default;
    k.sidebar_primary_foreground = c.text_on_accent;
    k.success = c.status_success;
    k.warning = c.status_warning;
    k.danger = c.status_danger;
    k.info = c.status_info;
}

/// The two-layer shadow of an elevation (design-system.md section 5), tinted with the
/// `shadow.key` and `shadow.ambient` tokens.
#[must_use]
pub fn shadows(c: &Colors, e: tokens::Elevation) -> Vec<gpui::BoxShadow> {
    let layer = |color: Hsla, l: tokens::ShadowLayer| gpui::BoxShadow {
        color,
        offset: gpui::point(px(0.0), px(l.y)),
        blur_radius: px(l.blur),
        spread_radius: px(0.0),
        inset: false,
    };
    vec![
        layer(c.shadow_key, e.key),
        layer(c.shadow_ambient, e.ambient),
    ]
}

/// The `tnum` OpenType feature, shared so every numeric element uses one allocation (the
/// gpui-pre 0.3.16 type holds an `Arc<Vec<..>>`, so it cannot be a `const`).
pub static TNUM: LazyLock<gpui::FontFeatures> =
    LazyLock::new(|| gpui::FontFeatures(Arc::new(vec![("tnum".into(), 1)])));

/// Applies a named step of the type scale to a styled element. This is the only way screens set
/// a font size (the token lint of task 2.14 forbids `text_size(` outside `cad_ui::{tokens, theme}`).
/// Sets size and weight; line height and tracking are left to the caller's layout.
pub trait TypeStyle: gpui::Styled + Sized {
    /// Tabular figures (`tnum`): every digit has the same width, so columns of numbers line up
    /// and a live value does not jitter while it changes (spec section 3). Use on every numeric
    /// readout and field.
    #[must_use]
    fn tabular(self) -> Self {
        self.font_features(TNUM.clone())
    }

    /// Set the font size and weight of `step`.
    #[must_use]
    fn type_step(self, step: tokens::TypeStep) -> Self {
        self.text_size(px(step.size))
            .font_weight(gpui::FontWeight(f32::from(step.weight)))
    }
}

impl<T: gpui::Styled> TypeStyle for T {}

/// The window background color the component theme currently paints (SELFTEST reads it).
#[must_use]
pub fn window_background(cx: &gpui::App) -> gpui::Hsla {
    cx.theme().colors.background
}

/// The primary text color the component theme currently applies (SELFTEST reads it to see that
/// the shell tokens switched).
#[must_use]
pub fn applied_text_primary(cx: &gpui::App) -> gpui::Hsla {
    cx.theme().colors.foreground
}

#[cfg(test)]
mod tests {
    use super::{colors, is_dark, map_colors};
    use crate::tokens::Material;
    use crate::widgets::component::ThemeColor;
    use gpui::WindowAppearance;

    #[test]
    fn is_dark_matches_both_dark_appearances_only() {
        assert!(is_dark(WindowAppearance::Dark));
        assert!(is_dark(WindowAppearance::VibrantDark));
        assert!(!is_dark(WindowAppearance::Light));
        assert!(!is_dark(WindowAppearance::VibrantLight));
    }

    struct Blank;
    impl gpui::Render for Blank {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::div()
        }
    }

    /// Components paint from `Theme.tokens`, but we write `Theme.colors`: a guard against a
    /// gpui-component upgrade that stops `Theme::update` carrying one over to the other.
    #[gpui::test]
    fn the_mapped_colors_reach_the_component_tokens(cx: &mut gpui::TestAppContext) {
        cx.update(crate::widgets::init);
        let (view, vcx) = cx.add_window_view(|_, _| Blank);
        for dark in [true, false] {
            let c = colors(dark, Material::Opaque);
            vcx.update(|window, cx| {
                view.update(cx, |_, cx| {
                    super::apply_theme(dark, Material::Opaque, window, cx);
                });
                let t = super::Theme::global(cx).tokens;
                assert_eq!(t.button_active.color, c.control_pressed);
                assert_eq!(t.button_hover.color, c.control_hover);
                assert_eq!(t.button_primary.color, c.accent_default);
                assert_eq!(t.background.color, c.surface_window);
                assert_eq!(t.selection.color, c.accent_subtle);
            });
        }
    }

    #[test]
    fn mapped_fields_equal_the_tokens() {
        for dark in [false, true] {
            let c = colors(dark, Material::Opaque);
            let mut k = ThemeColor::default();
            map_colors(&mut k, &c, false);
            assert_eq!(k.background, c.surface_window);
            assert_eq!(k.secondary_foreground, c.text_secondary);
            assert_eq!(k.secondary_active, c.control_pressed);
            assert_eq!(k.button_active, c.control_pressed);
            assert_eq!(k.button_primary, c.accent_default);
            assert_eq!(k.button_primary_hover, c.accent_hover);
            assert_eq!(k.button_primary_active, c.accent_pressed);
            assert_eq!(k.switch, c.control_fill);
            assert_eq!(k.slider_bar, c.accent_default);
            assert_eq!(k.progress_bar, c.accent_default);
            assert_eq!(k.list_active_border, c.accent_default);
            assert_eq!(k.sidebar_primary, c.accent_default);
            assert_eq!(k.tab_active, c.control_selected);
            assert_eq!(k.sidebar_accent, c.accent_subtle);
            assert_eq!(k.drag_border, c.border_focus);
            assert_eq!(k.ring, c.border_focus);
            map_colors(&mut k, &c, true);
            assert!(k.background.a < 0.01);
        }
    }
}
