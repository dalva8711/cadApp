//! A small fixture view with fixed hard-coded colours (deliberately not `cad_ui` tokens, so the
//! harness tests do not move when the design tokens do).
use super::{
    Scheme,
    states::{VisualState, forced},
};
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb, svg,
};
use gpui_kit_assets::IconName;

/// Window size of the fixture, in points.
pub const SIZE: (f32, f32) = (320.0, 200.0);
/// The viewport placeholder rect (x, y, w, h) in points; goldens mask it.
pub const VIEWPORT: (f32, f32, f32, f32) = (16.0, 100.0, 200.0, 80.0);
/// Button names, in tab order.
pub const NAMES: [&str; 5] = ["Select", "Sketch", "Extrude", "Fillet", "Export"];
/// Override ids of the buttons, parallel to `NAMES`.
pub const KEYS: [&str; 5] = ["btn-0", "btn-1", "btn-2", "btn-3", "btn-4"];

/// Injected differences, used to prove the harness notices them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tweak {
    /// Added to the red channel of the 1 pt separator line.
    pub border_delta: u8,
    /// Added to the viewport placeholder colour (masked, so it must not matter).
    pub viewport_shift: u8,
    /// Adds an icon-only button with no accessible name.
    pub unlabeled_button: bool,
    /// Adds an icon from a path that no asset source contains.
    pub missing_icon: bool,
}

/// The fixture.
pub struct Fixture {
    scheme: Scheme,
    tweak: Tweak,
}

impl Fixture {
    /// Creates the fixture for `scheme`.
    pub fn new(scheme: Scheme, tweak: Tweak) -> Self {
        Self { scheme, tweak }
    }
}

impl Render for Fixture {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.scheme == Scheme::Dark;
        let (bg, fg, btn, hover, press, ring, line) = if dark {
            (
                0x1E1E22u32,
                0xF2F2F5u32,
                0x3A3A40u32,
                0x48484F,
                0x2A2A2F,
                0x4C9AFF,
                0x6B7280,
            )
        } else {
            (
                0xF5F5F7, 0x1D1D1F, 0xE3E3E8, 0xD6D6DD, 0xC4C4CC, 0x0A64D8, 0x6B7280,
            )
        };
        let line = line + (u32::from(self.tweak.border_delta) << 16);
        let vp = 0x20A060u32 + u32::from(self.tweak.viewport_shift);

        let states: Vec<_> = KEYS
            .iter()
            .map(|k| forced(cx, k).unwrap_or(VisualState::Rest))
            .collect();
        let buttons = NAMES.iter().zip(states).enumerate().map(|(i, (name, st))| {
            let fill = match st {
                VisualState::Hover => hover,
                VisualState::Pressed => press,
                _ => btn,
            };
            div()
                .id(("btn", i))
                .role(Role::Button)
                .aria_label(*name)
                .focusable()
                .tab_stop(true)
                .w(px(56.))
                .h(px(28.))
                .rounded(px(6.))
                .border_2()
                .border_color(rgb(if st == VisualState::Focus { ring } else { fill }))
                .bg(rgb(fill))
                .text_color(rgb(fg))
                .text_size(px(11.))
                .opacity(if st == VisualState::Disabled {
                    0.4
                } else {
                    1.0
                })
                .flex()
                .items_center()
                .justify_center()
                .child(*name)
        });
        let mut toolbar = div()
            .id("toolbar")
            .role(Role::Toolbar)
            .aria_label("Tools")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(28.))
            .children(buttons);
        if self.tweak.unlabeled_button {
            toolbar = toolbar.child(
                div()
                    .id("mystery")
                    .role(Role::Button)
                    .focusable()
                    .tab_stop(true)
                    .w(px(28.))
                    .h(px(28.)),
            );
        }
        let icon = |path: gpui::SharedString| svg().path(path).size(px(16.)).text_color(rgb(fg));
        let mut root = div()
            .id("fixture")
            .role(Role::Group)
            .aria_label("Fixture")
            .size_full()
            .bg(rgb(bg))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(toolbar)
            .child(div().h(px(1.)).w_full().bg(rgb(line)))
            .child(icon(IconName::Search.path()))
            .child(
                div()
                    .id("viewport")
                    .absolute()
                    .left(px(VIEWPORT.0))
                    .top(px(VIEWPORT.1))
                    .w(px(VIEWPORT.2))
                    .h(px(VIEWPORT.3))
                    .bg(rgb(vp)),
            );
        if self.tweak.missing_icon {
            root = root.child(icon("icons/definitely-not-an-icon.svg".into()));
        }
        root
    }
}
