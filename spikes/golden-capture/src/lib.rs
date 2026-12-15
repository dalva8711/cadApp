//! Spike 2.8: shared view, assets and comparison helpers for the golden-capture paths.

use gpui::{
    AssetSource, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div,
    px,
};
use gpui_component::{
    ActiveTheme, Icon, Sizable, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    switch::Switch,
};
use gpui_kit_assets::IconName;
use image::RgbaImage;

/// Real Lucide icon assets, as the app would use (without them SVG icons render blank).
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        gpui_kit_assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        gpui_kit_assets::Assets.list(path)
    }
}

/// Window size in logical points.
pub const W: f32 = 360.0;
pub const H: f32 = 160.0;

/// Install the component library and the theme. Call once per app, before opening windows.
pub fn init(cx: &mut gpui::App, dark: bool) {
    gpui_component::init(cx);
    set_theme(cx, dark);
}

pub fn set_theme(cx: &mut gpui::App, dark: bool) {
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
}

/// The small view under test: text, a Lucide icon button, a primary button and a switch.
pub struct Gallery;

impl Render for Gallery {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .size_full()
            .bg(t.background)
            .text_color(t.foreground)
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child("Extrude profile 40 mm")
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(Button::new("a").icon(Icon::new(IconName::Search)).outline().small().label("Search"))
                    .child(Button::new("b").primary().small().label("Apply"))
                    .child(Button::new("c").icon(Icon::new(IconName::Box)).ghost().small()),
            )
            .child(Switch::new("s").checked(true))
    }
}

/// Pixel comparison result.
#[derive(Debug, Default, Clone)]
pub struct Diff {
    pub identical: bool,
    pub same_size: bool,
    pub differing_pixels: usize,
    /// Pixels where any channel differs by more than 2 (the ADR 0010 per-pixel tolerance).
    pub over_tolerance: usize,
    pub max_channel_delta: u8,
    pub total_pixels: usize,
}

pub fn diff(a: &RgbaImage, b: &RgbaImage) -> Diff {
    let mut d = Diff { same_size: a.dimensions() == b.dimensions(), ..Default::default() };
    if !d.same_size {
        return d;
    }
    d.total_pixels = (a.width() * a.height()) as usize;
    d.identical = a.as_raw() == b.as_raw();
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        let m = pa.0.iter().zip(pb.0.iter()).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
        if m > 0 {
            d.differing_pixels += 1;
            d.max_channel_delta = d.max_channel_delta.max(m);
        }
        if m > 2 {
            d.over_tolerance += 1;
        }
    }
    d
}

/// Number of non-background pixels, to prove the capture is not blank (icons, text rendered).
pub fn distinct_colors(img: &RgbaImage) -> usize {
    let mut s = std::collections::HashSet::new();
    for p in img.pixels() {
        s.insert(p.0);
    }
    s.len()
}

pub fn out_dir() -> std::path::PathBuf {
    let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/golden-spike");
    std::fs::create_dir_all(&d).ok();
    d
}
