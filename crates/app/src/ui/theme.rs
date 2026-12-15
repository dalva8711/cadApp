#![allow(clippy::unreadable_literal)] // hex color literals read best unseparated

//! Placeholder semantic color tokens. The real token set is `docs/specs/design-system.md` section 2
//! and moves into `cad-ui` in task 2.13; until then only the values task 2.11 needs (the
//! translucent/opaque sidebar, toolbar and window surfaces) follow the spec's table exactly.
//! Screens read tokens by role (`toolbar`, `text`, ...) and never hard-code colors.

use cad_render::Theme as ViewportTheme;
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
    pub toolbar: Hsla,
    pub sidebar: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub separator: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub segment_track: Hsla,
    pub segment_thumb: Hsla,
    pub chip_background: Hsla,
}

impl Tokens {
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

/// The 3D viewport's appearance for a theme. `cad-render` owns the clear colors, so the
/// `NativeView` background and the renderer's clear color can never drift apart.
pub fn viewport_theme(dark: bool) -> ViewportTheme {
    if dark {
        ViewportTheme::DARK
    } else {
        ViewportTheme::LIGHT
    }
}

/// The viewport background as a GPUI color (for `NativeView::set_background`).
pub fn viewport_background(dark: bool) -> gpui::Rgba {
    let [r, g, b] = viewport_theme(dark).clear;
    rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
}
