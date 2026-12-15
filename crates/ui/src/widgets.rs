//! Thin wrappers between the screens and `gpui-component` (ADR 0002, "Churn and size"; ADR 0007).
//! This is the only module in the workspace that names `gpui_component`, `gpui_base` or
//! `gpui_kit_assets`, so an upstream API break touches only this module.

use gpui::{IntoElement, ParentElement, SharedString, Styled, div, px};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};
use gpui_kit_assets::IconName;

/// The window root every window's content must sit under (it hosts the component library's
/// overlays, such as tooltips and popovers).
pub use gpui_component::Root;

/// The text-input edit actions. The command registry backs `edit.undo`, `edit.redo`, `edit.cut`,
/// `edit.copy`, `edit.paste` and `edit.select_all` with these types (ADR 0008), so a focused text
/// field's own handler takes them (and the menu item is enabled exactly then); the document's
/// handler (Phase 5) takes undo and redo otherwise.
pub use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};

/// Component-library items the rest of `cad-ui` maps onto (for example `theme`), kept behind this
/// module so `gpui_component` is named in one place.
pub(crate) mod component {
    pub(crate) use gpui_component::{ActiveTheme, Theme, ThemeColor, ThemeMode};
}

gpui_kit_assets::icon_assets!(
    ExtraIcons,
    [
        MousePointer2,
        PencilLine,
        ArrowUpFromLine,
        Box,
        Sun,
        Moon,
        SunMoon,
        Folder,
        Layers,
        ChevronRight,
        ChevronDown
    ]
);

/// Icons the app uses, so screens don't name the asset crate either.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    /// The select tool (pointer).
    Select,
    /// The sketch tool.
    Sketch,
    /// The extrude feature.
    Extrude,
    /// A solid body.
    Body,
    /// The light appearance.
    Light,
    /// The dark appearance.
    Dark,
    /// Follow the system appearance.
    System,
    /// A grouping folder.
    Folder,
    /// A generic feature (a stack of layers).
    Layers,
    /// Disclosure arrow, collapsed.
    ChevronRight,
    /// Disclosure arrow, expanded.
    ChevronDown,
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
            Self::Folder => IconName::Folder,
            Self::Layers => IconName::Layers,
            Self::ChevronRight => IconName::ChevronRight,
            Self::ChevronDown => IconName::ChevronDown,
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

/// A toolbar icon button with an accessible name and tooltip.
#[must_use]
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
#[must_use]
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
#[must_use]
pub fn glyph(glyph: Glyph, size: f32) -> impl IntoElement {
    div().child(Icon::new(glyph.icon()).size(px(size)))
}
