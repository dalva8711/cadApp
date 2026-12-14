#![allow(clippy::unreadable_literal)] // hex color literals read best unseparated

//! Placeholder semantic color tokens, until `docs/specs/design-system.md` exists (Phase 2).
//! Screens read tokens by role (`toolbar`, `text`, ...) and never hard-code colors.

use cad_render::Theme as ViewportTheme;
use gpui::{Hsla, rgb, rgba};

/// Semantic colors for one appearance.
#[derive(Clone, Copy)]
pub struct Tokens {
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
    pub fn get(dark: bool) -> Self {
        if dark {
            Self {
                toolbar: rgba(0x2c2c30e8).into(),
                sidebar: rgba(0x28282cc0).into(),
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
                toolbar: rgba(0xf6f6f8eb).into(),
                sidebar: rgba(0xeeeef2c8).into(),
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
