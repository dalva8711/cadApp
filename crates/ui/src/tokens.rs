//! Placeholder semantic color tokens. The real token set is `docs/specs/design-system.md` section 2
//! and lands in task 2.13 (which also makes this module pure data, with no GPUI type, per ADR 0007);
//! until then only the values task 2.11 needs (the translucent/opaque sidebar, toolbar and window
//! surfaces) follow the spec's table exactly. Screens read tokens by role (`toolbar`, `text`, ...)
//! and never hard-code colors.

#![allow(clippy::unreadable_literal)] // hex color literals read best unseparated

use gpui::{Hsla, rgb, rgba};

/// Whether the sidebar and toolbar are drawn over the window blur (design-system.md section 6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Material {
    /// Tinted translucent fills over `WindowBackgroundAppearance::Blurred`.
    Translucent,
    /// The `.opaque` twins over an opaque window: macOS Reduce Transparency, blur failure, goldens.
    Opaque,
}

/// Semantic colors for one appearance.
#[derive(Clone, Copy)]
pub struct Tokens {
    /// `surface.window`: the fill behind everything when the window is opaque. Fully transparent
    /// while translucent, so the blur shows through (no opaque ancestor behind a translucent region).
    pub window: Hsla,
    /// `surface.toolbar`: the toolbar fill.
    pub toolbar: Hsla,
    /// `surface.sidebar`: the sidebar fill.
    pub sidebar: Hsla,
    /// `text.primary`.
    pub text: Hsla,
    /// `text.secondary`.
    pub text_secondary: Hsla,
    /// `text.tertiary`.
    pub text_tertiary: Hsla,
    /// `border.hairline`: separators between regions.
    pub separator: Hsla,
    /// `control.hover`: hover fills.
    pub hover: Hsla,
    /// `accent.default`: selection, focus and primary actions.
    pub accent: Hsla,
    /// The segmented control track.
    pub segment_track: Hsla,
    /// The segmented control selected thumb.
    pub segment_thumb: Hsla,
    /// The viewport overlay chip background (becomes `surface.overlay` in task 2.13).
    pub chip_background: Hsla,
}

impl Tokens {
    /// The tokens for one appearance (`dark`) and surface material.
    #[must_use]
    pub fn get(dark: bool, material: Material) -> Self {
        let opaque = material == Material::Opaque;
        let mut t = Self::base(dark);
        if opaque {
            // `surface.window` / `.opaque` twins (design-system.md section 2.4).
            t.window = rgb(if dark { 0x1e1f22 } else { 0xf5f5f7 }).into();
            t.toolbar = rgb(if dark { 0x2e2f33 } else { 0xf8f8fa }).into();
            t.sidebar = rgb(if dark { 0x2a2b2f } else { 0xe6e6eb }).into();
        }
        t
    }

    fn base(dark: bool) -> Self {
        if dark {
            Self {
                window: gpui::transparent_black(),
                toolbar: rgba(0x2e2f33e6).into(),
                sidebar: rgba(0x2a2b2fd1).into(),
                text: rgb(0xf5f5f7).into(),
                text_secondary: rgb(0x98989d).into(),
                text_tertiary: rgb(0x8e8e93).into(),
                separator: rgba(0xffffff17).into(),
                hover: rgba(0xffffff12).into(),
                accent: rgb(0x0a84ff).into(),
                segment_track: rgba(0xffffff14).into(),
                segment_thumb: rgba(0xffffff2e).into(),
                chip_background: rgba(0x00000055).into(),
            }
        } else {
            Self {
                window: gpui::transparent_black(),
                toolbar: rgba(0xf8f8fae6).into(),
                sidebar: rgba(0xebebf0e0).into(),
                text: rgb(0x1d1d1f).into(),
                text_secondary: rgb(0x6e6e73).into(),
                text_tertiary: rgb(0x6e6e73).into(),
                separator: rgba(0x0000001a).into(),
                hover: rgba(0x0000000d).into(),
                accent: rgb(0x007aff).into(),
                segment_track: rgba(0x0000000f).into(),
                segment_thumb: rgb(0xffffff).into(),
                chip_background: rgba(0xffffff99).into(),
            }
        }
    }
}
