//! The main window: toolbar stub, a side panel stub, and the 3D viewport.

use crate::app_state::{self, AppState, SettingsHandle};
use crate::commands::registry::{
    FocusNextRegion, FocusPrevRegion, ToggleInspector, ToggleSidebar, ToggleTimeline,
};
use crate::native::{self, DisplayOptionsObserver};
use crate::perf;
use crate::selftest;
use crate::theme_follow::{self, ThemeFollow};
use crate::viewport::Viewport;
use cad_ui::model::fixtures::Fixture;
use cad_ui::shell::{
    self, Layout, LayoutRequest, Panel, PanelIntent, Region, RegionBounds, Shell, ShellEvent,
    ShellFocus,
};
use cad_ui::theme;
use cad_ui::theme::TypeStyle as _;
use cad_ui::tokens::{self, Material};
use cad_ui::widgets::{self, Glyph};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render,
    Role, Styled, Subscription, WeakEntity, Window, WindowBackgroundAppearance, div, prelude::*,
    px,
};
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
    /// Test hook, like `forced_reduce_transparency`, for Reduce Motion. `REDUCE_MOTION=1` sets
    /// `Some(true)` at start.
    forced_reduce_motion: Option<bool>,
    _display_options: Option<DisplayOptionsObserver>,
    pub viewport: Entity<Viewport>,
    /// Per-window application state: the document name, panel layout and text-input focus flag.
    pub app: Entity<AppState>,
    shell_focus: ShellFocus,
    /// Where each region was last painted (SELFTEST reads it).
    pub region_bounds: RegionBounds,
    last_window_title: String,
    text_input_watch: app_state::TextInputWatch,
    _app_subscription: Subscription,
}

/// The main window's workspace, so `app.*` commands (global listeners) can reach it.
struct MainWindow {
    handle: gpui::AnyWindowHandle,
    workspace: WeakEntity<Workspace>,
}

impl gpui::Global for MainWindow {}

/// The sink for the `app.*` global commands (ADR 0008). The theme commands change the main
/// window's theme; the palette, settings and about commands arrive with tasks 2.30, 2.33 and 2.31.
pub fn app_command_sink() -> crate::commands::global::CommandSink {
    Rc::new(|id, cx| {
        let pref = match id.as_str() {
            "app.theme_system" => ThemePref::System,
            "app.theme_light" => ThemePref::Light,
            "app.theme_dark" => ThemePref::Dark,
            _ => return,
        };
        let Some((handle, ws)) = cx
            .try_global::<MainWindow>()
            .map(|m| (m.handle, m.workspace.clone()))
        else {
            return;
        };
        let _ = handle.update(cx, |_, window, cx| {
            let _ = ws.update(cx, |w, cx| w.set_theme_pref(pref, window, cx));
        });
    })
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
        // SELFTEST depends on the auto-orbit, so it starts with Reduce Motion forced off whatever
        // the OS says; `reduce_motion_check` hands control back to the OS at its end.
        let forced_reduce_motion = if selftest {
            Some(false)
        } else {
            (std::env::var("REDUCE_MOTION").as_deref() == Ok("1")).then_some(true)
        };
        let reduce_motion =
            theme_follow::effective_flag(forced_reduce_motion, native::reduce_motion_enabled);
        cx.set_reduce_motion(reduce_motion);
        // PAUSE=1 stops the rotation (idle-CPU measurement); SELFTEST starts it and stops it
        // itself so it can assert that an idle viewport renders no frames.
        let auto_rotate = std::env::var("PAUSE").as_deref() != Ok("1");
        let start_ms = perf::process_start_unix_ms();
        let viewport =
            cx.new(|cx| Viewport::new(dark, auto_rotate, reduce_motion, start_ms, window, cx));
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.theme_pref == ThemePref::System {
                this.apply_theme(window, cx);
            }
        })
        .detach();
        // The panel layout depends on the window size (collapse rules), so a resize re-renders.
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        let forced_reduce_transparency =
            (std::env::var("REDUCE_TRANSPARENCY").as_deref() == Ok("1")).then_some(true);
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let display_options = DisplayOptionsObserver::new(tx);
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while rx.next().await.is_some() {
                let alive = this.update_in(cx, Workspace::refresh_display_options);
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let app = cx.new(|cx| AppState::new(SettingsHandle::default(), cx));
        let app_subscription = cx.observe(&app, |_, _, cx| cx.notify());
        let mut this = Self {
            focus: cx.focus_handle(),
            tool: Tool::Select,
            theme_pref,
            dark,
            material: Material::Translucent,
            material_refreshes: 0,
            forced_reduce_transparency,
            forced_reduce_motion,
            _display_options: display_options,
            viewport,
            app,
            shell_focus: ShellFocus {
                toolbar: cx.focus_handle(),
                sidebar: cx.focus_handle(),
                inspector: cx.focus_handle(),
                timeline: cx.focus_handle(),
                timeline_header: cx.focus_handle(),
            },
            region_bounds: RegionBounds::default(),
            last_window_title: String::new(),
            text_input_watch: app_state::TextInputWatch::default(),
            _app_subscription: app_subscription,
        };
        cx.set_global(MainWindow {
            handle: window.window_handle(),
            workspace: cx.weak_entity(),
        });
        this.refresh_display_options(window, cx);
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
        theme_follow::resolve_dark(pref, window.appearance())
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
        self.refresh_display_options(window, cx);
    }

    /// Test hook for SELFTEST: force Reduce Motion on/off, or `None` to follow the OS.
    pub fn force_reduce_motion(
        &mut self,
        forced: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forced_reduce_motion = forced;
        self.refresh_display_options(window, cx);
    }

    /// The OS posts one notification for every accessibility display option, so a change
    /// re-reads both Reduce Transparency and Reduce Motion.
    fn refresh_display_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reduce_motion =
            theme_follow::effective_flag(self.forced_reduce_motion, native::reduce_motion_enabled);
        if cx.reduce_motion() != reduce_motion {
            // GPUI's flag is what every `cad-ui` animation reads (`cad_ui::motion`).
            cx.set_reduce_motion(reduce_motion);
            cx.notify();
        }
        self.viewport
            .update(cx, |v, _| v.set_reduce_motion(reduce_motion));
        self.refresh_material(window, cx);
    }

    /// Re-read Reduce Transparency (design-system.md section 6) and switch the window between
    /// `Blurred` + translucent sidebar/toolbar and `Opaque` + their `.opaque` twins.
    fn refresh_material(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.material_refreshes += 1;
        let reduce = theme_follow::effective_flag(
            self.forced_reduce_transparency,
            native::reduce_transparency_enabled,
        );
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
        let follow = ThemeFollow::resolve(self.theme_pref, window.appearance(), self.material);
        self.dark = follow.dark;
        theme::apply_theme_colors(follow.dark, self.material, follow.colors, window, cx);
        self.viewport
            .update(cx, |v, cx| v.set_dark(follow.dark, cx));
        cx.notify();
    }

    /// The tool controls shown after the title (task 2.21 replaces them).
    fn tools(&self, tokens: &theme::Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = div()
            .id("tools")
            .role(Role::Group)
            .aria_label("Modeling tools")
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_0_5))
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
            .p(px(tokens::SPACE_0_5))
            .gap(px(tokens::SPACE_0_5))
            .rounded(px(tokens::RADIUS_SEGMENT_TRACK))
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
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_6))
            .child(tools)
            .child(theme_segment)
    }

    /// The shell geometry for the current window size and panel intents.
    pub fn layout(&self, window: &Window, cx: &App) -> Layout {
        let size = window.viewport_size();
        self.layout_for((f32::from(size.width), f32::from(size.height)), cx)
    }

    /// The shell geometry for a window of `size` points (SELFTEST computes what the viewport
    /// should measure after a resize).
    pub fn layout_for(&self, size: (f32, f32), cx: &App) -> Layout {
        let panels = self.app.read(cx).panels;
        Layout::compute(LayoutRequest {
            window: size,
            sidebar: panels.sidebar,
            inspector: panels.inspector,
            timeline: panels.timeline,
            sidebar_width: panels.sidebar_width(),
            inspector_width: panels.inspector_width(),
        })
    }

    fn handle_shell_event(
        &mut self,
        event: ShellEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ShellEvent::Resize { panel, width } => self.app.update(cx, |a, cx| {
                match panel {
                    Panel::Sidebar => a.panels.set_sidebar_width(width),
                    Panel::Inspector => a.panels.set_inspector_width(width),
                    Panel::Timeline => {}
                }
                cx.notify();
            }),
            ShellEvent::ResetWidth(panel) => self.app.update(cx, |a, cx| {
                match panel {
                    Panel::Sidebar => a.panels.set_sidebar_width(tokens::SIDEBAR_WIDTH),
                    Panel::Inspector => a.panels.set_inspector_width(tokens::INSPECTOR_WIDTH),
                    Panel::Timeline => {}
                }
                cx.notify();
            }),
            ShellEvent::Toggle(panel) => self.toggle_panel(panel, window, cx),
        }
    }

    /// `view.toggle_sidebar`, `view.toggle_inspector`, `view.toggle_timeline`: flip the panel's
    /// effective state. Hiding a panel that holds focus moves focus to the viewport.
    pub fn toggle_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.layout(window, cx);
        let intent = PanelIntent::toggled(layout.is_open(panel));
        self.app.update(cx, |a, cx| {
            a.panels.set_intent(panel, intent);
            cx.notify();
        });
        if intent == PanelIntent::Closed {
            let region = match panel {
                Panel::Sidebar => Region::Sidebar,
                Panel::Inspector => Region::Inspector,
                Panel::Timeline => Region::Timeline,
            };
            // The timeline's header stays on screen when it collapses, so only focus in its
            // body has to move.
            let header_focused = panel == Panel::Timeline
                && self
                    .shell_focus
                    .timeline_header
                    .contains_focused(window, cx);
            if !header_focused && self.region_has_focus(region, window, cx) {
                self.focus_region(Region::Viewport, window, cx);
            }
        }
        cx.notify();
    }

    fn handle_for(&self, region: Region, cx: &App) -> FocusHandle {
        match region {
            Region::Viewport => self.viewport.read(cx).host_focus().clone(),
            other => self
                .shell_focus
                .handle(other)
                .cloned()
                .unwrap_or_else(|| self.focus.clone()),
        }
    }

    fn region_has_focus(&self, region: Region, window: &Window, cx: &App) -> bool {
        self.handle_for(region, cx).contains_focused(window, cx)
    }

    /// The region that currently holds keyboard focus.
    pub fn focused_region(&self, window: &Window, cx: &App) -> Option<Region> {
        Region::ORDER
            .into_iter()
            .find(|r| self.region_has_focus(*r, window, cx))
    }

    /// Moves focus to `region`. The toolbar band isn't a Tab stop itself, so focusing it hands
    /// focus on to its first tool.
    pub fn focus_region(&mut self, region: Region, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.handle_for(region, cx);
        window.focus(&handle, cx);
        if region == Region::Toolbar {
            window.focus_next(cx);
        }
    }

    /// `window.focus_next_region` / `window.focus_prev_region` (F6, shift-F6).
    fn cycle_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.layout(window, cx);
        let current = self.focused_region(window, cx);
        if let Some(next) = shell::cycle_region(current, forward, |r| layout.is_visible(r)) {
            self.focus_region(next, window, cx);
        }
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        app_state::watch_text_input_focus(&self.app, &mut self.text_input_watch, window, cx);
        let tokens = theme::colors(self.dark, self.material);
        let layout = self.layout(window, cx);
        let title = self.app.read(cx).document_name().to_owned();
        if self.last_window_title != title {
            window.set_window_title(&title);
            self.last_window_title.clone_from(&title);
        }
        let text_input_focused = self.app.read(cx).text_input_focused;
        let weak = cx.weak_entity();
        let on_event: shell::ShellHandler = Rc::new(move |event, window, cx| {
            let _ = weak.update(cx, |this, cx| this.handle_shell_event(event, window, cx));
        });
        let sidebar = shell::sidebar_content(&tokens, &Fixture::Empty.tree());
        let inspector = shell::inspector_content(&tokens, &Fixture::Empty.inspector());
        let timeline = shell::timeline_content(&tokens, &Fixture::Empty.timeline());
        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .size_full()
            .font_family(".SystemUIFont")
            .type_step(tokens::TYPE_BODY)
            .text_color(tokens.text_primary)
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.toggle_panel(Panel::Sidebar, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleInspector, window, cx| {
                this.toggle_panel(Panel::Inspector, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTimeline, window, cx| {
                this.toggle_panel(Panel::Timeline, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusNextRegion, window, cx| {
                this.cycle_focus(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPrevRegion, window, cx| {
                this.cycle_focus(false, window, cx);
            }))
            // `edit.undo` / `edit.redo`: ADR 0008 registers the document's handler only while the
            // command is enabled. In Phase 2 that is exactly while a text input has focus, and
            // the input's own (deeper) handler takes the action first; this fallback is where
            // `Document::undo` / `redo` plug in with Phase 5.
            .when(text_input_focused, |d| {
                d.on_action(cx.listener(|_, _: &widgets::Undo, _, _| {}))
                    .on_action(cx.listener(|_, _: &widgets::Redo, _, _| {}))
            })
            .child(
                Shell::new(
                    tokens,
                    title,
                    layout,
                    self.shell_focus.clone(),
                    self.region_bounds.clone(),
                    on_event,
                )
                .toolbar(self.tools(&tokens, cx))
                .viewport(self.viewport.clone())
                .sidebar(sidebar)
                .inspector(inspector)
                .timeline(timeline),
            )
    }
}
