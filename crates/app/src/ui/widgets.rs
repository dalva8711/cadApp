//! Thin wrappers between the screens and `gpui-component` (ADR 0002, "Churn and size"). Screens
//! never import `gpui_component` directly, so an upstream API break touches only this module.

use gpui::{IntoElement, ParentElement, SharedString, Styled, div, px};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};
use gpui_kit_assets::IconName;

gpui_kit_assets::icon_assets!(
    ExtraIcons,
    [
        MousePointer2,
        PencilLine,
        ArrowUpFromLine,
        Box,
        Sun,
        Moon,
        SunMoon
    ]
);

/// Icons the app uses, so screens don't name the asset crate either.
#[derive(Clone, Copy)]
pub enum Glyph {
    Select,
    Sketch,
    Extrude,
    Body,
    Light,
    Dark,
    System,
}

impl Glyph {
    fn icon(self) -> IconName {
        match self {
            Self::Select => IconName::MousePointer2,
            Self::Sketch => IconName::PencilLine,
            Self::Extrude => IconName::ArrowUpFromLine,
            Self::Body => IconName::Box,
            Self::Light => IconName::Sun,
            Self::Dark => IconName::Moon,
            Self::System => IconName::SunMoon,
        }
    }
}

/// The asset source: the app's icon subset first, then the full set.
pub struct AppAssets;

impl gpui::AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut all = gpui_kit_assets::Assets.list(path)?;
        all.extend(ExtraIcons.list(path)?);
        all.sort();
        all.dedup();
        Ok(all)
    }
}

/// Initialise the component library. Call once at startup.
pub fn init(cx: &mut gpui::App) {
    gpui_component::init(cx);
}

/// Switch the component library between light and dark and retune it toward macOS (system font,
/// 13 pt, softer radii, the semantic tokens' accent and separators).
pub fn apply_theme<V: 'static>(
    dark: bool,
    material: super::theme::Material,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<V>,
) {
    use gpui_component::{Theme, ThemeMode};
    let tokens = super::theme::Tokens::get(dark, material);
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
pub fn window_background(cx: &gpui::App) -> gpui::Hsla {
    use gpui_component::ActiveTheme as _;
    cx.theme().colors.background
}

/// A toolbar icon button with an accessible name and tooltip.
pub fn tool_button(id: &str, glyph: Glyph, label: &'static str, selected: bool) -> Button {
    use gpui_base::Selectable as _;
    Button::new(SharedString::from(id.to_owned()))
        .icon(Icon::new(glyph.icon()))
        .ghost()
        .selected(selected)
        .accessibility_label(label)
        .tooltip(label)
        .w(px(34.))
        .h(px(30.))
        .rounded(px(7.))
}

/// A compact icon button for a segmented control.
pub fn segment_button(id: &str, glyph: Glyph, label: &'static str, selected: bool) -> Button {
    use gpui_base::Selectable as _;
    Button::new(SharedString::from(id.to_owned()))
        .icon(Icon::new(glyph.icon()))
        .ghost()
        .xsmall()
        .selected(selected)
        .accessibility_label(label)
        .tooltip(label)
        .w(px(28.))
        .h(px(24.))
        .rounded(px(6.))
}

/// An icon element for tree rows and the like.
pub fn glyph(glyph: Glyph, size: f32) -> impl IntoElement {
    div().child(Icon::new(glyph.icon()).size(px(size)))
}
