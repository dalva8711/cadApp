//! The main window: toolbar stub, a side panel stub, and the 3D viewport.

use crate::native::{self, DisplayOptionsObserver};
use crate::perf;
use crate::selftest;
use crate::viewport::Viewport;
use cad_ui::theme;
use cad_ui::theme::{Colors, TypeStyle as _};
use cad_ui::tokens::{self, Material};
use cad_ui::widgets::{self, Glyph};
use gpui::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, MouseButton,
    ParentElement, Pixels, Render, Role, Styled, Window, WindowBackgroundAppearance, canvas, div,
    prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Sketch,
    Extrude,
}

impl Tool {
    const ALL: [Self; 3] = [Self::Select, Self::Sketch, Self::Extrude];

    fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Sketch => "Sketch",
            Self::Extrude => "Extrude",
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Self::Select => Glyph::Select,
            Self::Sketch => Glyph::Sketch,
            Self::Extrude => Glyph::Extrude,
        }
    }
}

pub struct Workspace {
    focus: FocusHandle,
    tool: Tool,
    theme_pref: ThemePref,
    dark: bool,
    material: Material,
    material_refreshes: u32,
    /// Test hook: `Some(true)` behaves as if macOS Reduce Transparency were on, `Some(false)` as
    /// if it were off; `None` follows the OS. `REDUCE_TRANSPARENCY=1` sets `Some(true)` at start.
    forced_reduce_transparency: Option<bool>,
    _display_options: Option<DisplayOptionsObserver>,
    pub viewport: Entity<Viewport>,
    pub sidebar_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme_pref = match std::env::var("THEME").as_deref() {
            Ok("light") => ThemePref::Light,
            Ok("dark") => ThemePref::Dark,
            _ => ThemePref::System,
        };
        let dark = Self::resolve_dark(theme_pref, window);
        let selftest = std::env::var("SELFTEST").as_deref() == Ok("1");
        // PAUSE=1 stops the rotation (idle-CPU measurement); SELFTEST starts it and stops it
        // itself so it can assert that an idle viewport renders no frames.
        let auto_rotate = std::env::var("PAUSE").as_deref() != Ok("1");
        let start_ms = perf::process_start_unix_ms();
        let viewport = cx.new(|cx| Viewport::new(dark, auto_rotate, start_ms, window, cx));
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.theme_pref == ThemePref::System {
                this.apply_theme(window, cx);
            }
        })
        .detach();
        let forced_reduce_transparency =
            (std::env::var("REDUCE_TRANSPARENCY").as_deref() == Ok("1")).then_some(true);
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let display_options = DisplayOptionsObserver::new(tx);
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while rx.next().await.is_some() {
                let alive = this.update_in(cx, Workspace::refresh_material);
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            focus: cx.focus_handle(),
            tool: Tool::Select,
            theme_pref,
            dark,
            material: Material::Translucent,
            material_refreshes: 0,
            forced_reduce_transparency,
            _display_options: display_options,
            viewport,
            sidebar_bounds: Rc::new(Cell::new(Bounds::default())),
        };
        this.refresh_material(window, cx);
        this.focus.focus(window, cx);
        if selftest {
            selftest::start(cx.entity().downgrade(), window, cx);
        }
        if let Some(secs) = std::env::var("RUN_SECS")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            // Reject NaN, infinities, negatives and absurd values: `from_secs_f32` panics on them.
            .filter(|s| s.is_finite() && *s > 0.0 && *s <= 86_400.0)
        {
            let viewport = this.viewport.clone();
            cx.spawn(async move |_, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs_f32(secs))
                    .await;
                cx.update(|cx| {
                    let stats = viewport.update(cx, |v, _| v.finish());
                    eprintln!(
                        "==== SUMMARY ==== frames={} fps_mean={:.1} frame_ms p50={:.2} p95={:.2} max={:.2}",
                        stats.frames, stats.fps, stats.p50_ms, stats.p95_ms, stats.max_ms
                    );
                    cx.quit();
                });
            })
            .detach();
        }
        this
    }

    fn resolve_dark(pref: ThemePref, window: &Window) -> bool {
        match pref {
            ThemePref::Light => false,
            ThemePref::Dark => true,
            ThemePref::System => cad_ui::is_dark(window.appearance()),
        }
    }

    pub fn set_theme_pref(&mut self, pref: ThemePref, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_pref = pref;
        self.apply_theme(window, cx);
    }

    /// How many times the material was re-evaluated (SELFTEST observes the OS notification path).
    pub fn material_refreshes(&self) -> u32 {
        self.material_refreshes
    }

    pub fn is_dark(&self) -> bool {
        self.dark
    }

    pub fn material(&self) -> Material {
        self.material
    }

    /// Test hook for SELFTEST: force Reduce Transparency on/off, or `None` to follow the OS.
    pub fn force_reduce_transparency(
        &mut self,
        forced: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forced_reduce_transparency = forced;
        self.refresh_material(window, cx);
    }

    /// Re-read Reduce Transparency (design-system.md section 6) and switch the window between
    /// `Blurred` + translucent sidebar/toolbar and `Opaque` + their `.opaque` twins.
    fn refresh_material(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.material_refreshes += 1;
        let reduce = self
            .forced_reduce_transparency
            .unwrap_or_else(native::reduce_transparency_enabled);
        self.material = if reduce {
            Material::Opaque
        } else {
            Material::Translucent
        };
        window.set_background_appearance(if reduce {
            WindowBackgroundAppearance::Opaque
        } else {
            WindowBackgroundAppearance::Blurred
        });
        self.apply_theme(window, cx);
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = Self::resolve_dark(self.theme_pref, window);
        self.dark = dark;
        theme::apply_theme(dark, self.material, window, cx);
        self.viewport.update(cx, |v, cx| v.set_dark(dark, cx));
        cx.notify();
    }

    fn toolbar(&self, tokens: &Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = div()
            .id("tools")
            .role(Role::Toolbar)
            .aria_label("Modeling tools")
            .flex()
            .items_center()
            .gap(px(2.))
            .children(Tool::ALL.iter().map(|&tool| {
                widgets::tool_button(
                    &format!("tool-{}", tool.label()),
                    tool.glyph(),
                    tool.label(),
                    self.tool == tool,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tool = tool;
                    cx.notify();
                }))
            }));
        let theme_segment = div()
            .id("theme")
            .role(Role::RadioGroup)
            .aria_label("Appearance")
            .flex()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(tokens.control_fill)
            .children(
                [
                    (ThemePref::System, Glyph::System, "Match system"),
                    (ThemePref::Light, Glyph::Light, "Light"),
                    (ThemePref::Dark, Glyph::Dark, "Dark"),
                ]
                .into_iter()
                .map(|(pref, glyph, label)| {
                    widgets::segment_button(
                        &format!("theme-{label}"),
                        glyph,
                        label,
                        self.theme_pref == pref,
                    )
                    .when(self.theme_pref == pref, |b| b.bg(tokens.control_selected))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_theme_pref(pref, window, cx);
                    }))
                }),
            );
        div()
            .id("toolbar")
            .h(px(52.))
            .w_full()
            .flex()
            .items_center()
            .bg(tokens.surface_toolbar)
            .border_b_1()
            .border_color(tokens.border_hairline)
            .on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            // Room for the traffic lights, then the document title, aligned with the side panel.
            .child(
                div()
                    .w(px(240.))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(84.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .type_step(tokens::TYPE_BODY_EMPHASIS)
                                    .text_color(tokens.text_primary)
                                    .child("Hello cube"),
                            )
                            .child(
                                div()
                                    .type_step(tokens::TYPE_CAPTION)
                                    .text_color(tokens.text_secondary)
                                    .child("Untitled"),
                            ),
                    ),
            )
            .child(div().pl(px(12.)).child(tools))
            .child(div().flex_1())
            .child(div().pr(px(14.)).child(theme_segment))
    }

    fn sidebar(&self, tokens: &Colors) -> impl IntoElement {
        let bounds = self.sidebar_bounds.clone();
        div()
            .id("sidebar")
            .relative()
            .w(px(240.))
            .h_full()
            .flex()
            .flex_col()
            .bg(tokens.surface_sidebar)
            .border_r_1()
            .border_color(tokens.border_hairline)
            .px(px(10.))
            .pt(px(10.))
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .px(px(8.))
                    .pb(px(6.))
                    .type_step(tokens::TYPE_CAPTION)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(tokens.text_secondary)
                    .child("Browser"),
            )
            .child(
                div()
                    .id("body-row")
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .type_step(tokens::TYPE_BODY)
                    .text_color(tokens.text_primary)
                    .child(widgets::glyph(Glyph::Body, 15.))
                    .child("Body 1"),
            )
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = theme::colors(self.dark, self.material);
        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .font_family(".SystemUIFont")
            .type_step(tokens::TYPE_BODY)
            .text_color(tokens.text_primary)
            .child(self.toolbar(&tokens, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(&tokens))
                    .child(div().flex_1().h_full().child(self.viewport.clone())),
            )
    }
}
