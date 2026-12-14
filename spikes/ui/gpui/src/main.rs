//! Spike 1.11c: the UI bake-off mock screen on GPUI (gpui-pre 0.3.16) + gpui-component 0.13.0,
//! with the wgpu 31 viewport hosted through `NativeView` + `CAMetalLayer` (task 1.3).
//!
//! Env contract (shared by all frameworks):
//!   THEME=light|dark   force the theme (otherwise follow the system; the toolbar can override)
//!   RUN_SECS=N         auto-quit after N seconds and print a summary
//!   PAUSE=1            stop the cube rotation (idle-CPU measurement)
//!   SELFTEST=1         in-process synthetic input (NSEvents posted to our own NSWindow)
//!   CUBES=N            N^3 instanced cubes (stress)
//! Prints FIRST_PRESENT_MS=<ms since process start> once, and fps / frame-time p50/p95 every 2 s.
//!
//! Throwaway code (see spikes/README.md).

mod renderer;
mod selftest;
mod viewport;

use gpui::{
    Action, App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable, Hsla, IntoElement,
    KeyBinding, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, Role,
    SharedString, Styled, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, actions, canvas, div, point, prelude::*, px, rgb, rgba, size,
};
use gpui_component::{
    Icon, Root, Sizable, Theme, ThemeMode, WindowExt,
    button::{Button, ButtonVariants},
    command::{Command, CommandItem, CommandState},
    input::{InputState, NumberInput},
};
use gpui_base::Selectable;
use gpui_kit_assets::IconName as Lucide;
use std::cell::Cell;
use std::rc::Rc;
use viewport::Viewport;

actions!(
    cad,
    [SelectTool, SketchTool, ExtrudeTool, RevolveTool, FilletTool, ChamferTool, ShellTool, HoleTool, MeasureTool, OpenPalette]
);

gpui_kit_assets::icon_assets!(
    ExtraIcons,
    [
        MousePointer2, PencilLine, ArrowUpFromLine, Rotate3d, SquareRoundCorner, SquareSlash, Box,
        CircleDot, Ruler, Boxes, Axis3d, Layers, FileBox, Command, SunMoon, Cylinder, Scaling, Grid3x3, Search, Sun, Moon,
        ChevronRight, ChevronDown, Folder, PanelLeft, Check
    ]
);

struct AppAssets;
impl gpui::AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(b) = ExtraIcons.load(path)? {
            return Ok(Some(b));
        }
        gpui_kit_assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut p = gpui_kit_assets::Assets.list(path)?;
        p.extend(ExtraIcons.list(path)?);
        p.sort();
        p.dedup();
        Ok(p)
    }
}

/// Wall-clock ms since the Unix epoch.
pub fn now_unix_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// Process start time (ms since the Unix epoch) from the kernel, so FIRST_PRESENT_MS includes
/// dyld/loader time before `main`.
fn process_start_unix_ms() -> f64 {
    // SAFETY: proc_pidinfo writes at most `size` bytes into a zeroed, correctly sized struct.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        let n = libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        );
        if n == size {
            info.pbi_start_tvsec as f64 * 1000.0 + info.pbi_start_tvusec as f64 / 1000.0
        } else {
            now_unix_ms()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Sketch,
    Extrude,
    Revolve,
    Fillet,
    Chamfer,
    Shell,
    Hole,
    Measure,
}

impl Tool {
    pub const ALL: [Tool; 9] = [
        Tool::Select, Tool::Sketch, Tool::Extrude, Tool::Revolve, Tool::Fillet, Tool::Chamfer, Tool::Shell, Tool::Hole, Tool::Measure,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Sketch => "Sketch",
            Tool::Extrude => "Extrude",
            Tool::Revolve => "Revolve",
            Tool::Fillet => "Fillet",
            Tool::Chamfer => "Chamfer",
            Tool::Shell => "Shell",
            Tool::Hole => "Hole",
            Tool::Measure => "Measure",
        }
    }
    fn icon(self) -> Lucide {
        match self {
            Tool::Select => Lucide::MousePointer2,
            Tool::Sketch => Lucide::PencilLine,
            Tool::Extrude => Lucide::ArrowUpFromLine,
            Tool::Revolve => Lucide::Rotate3d,
            Tool::Fillet => Lucide::SquareRoundCorner,
            Tool::Chamfer => Lucide::SquareSlash,
            Tool::Shell => Lucide::Box,
            Tool::Hole => Lucide::CircleDot,
            Tool::Measure => Lucide::Ruler,
        }
    }
    /// Shortcut key (single letter, no modifiers) and its macOS virtual key code.
    pub fn key(self) -> (&'static str, u16) {
        match self {
            Tool::Select => ("v", 9),
            Tool::Sketch => ("s", 1),
            Tool::Extrude => ("e", 14),
            Tool::Revolve => ("r", 15),
            Tool::Fillet => ("f", 3),
            Tool::Chamfer => ("c", 8),
            Tool::Shell => ("l", 37),
            Tool::Hole => ("h", 4),
            Tool::Measure => ("m", 46),
        }
    }
    fn action(self) -> Box<dyn Action> {
        match self {
            Tool::Select => Box::new(SelectTool),
            Tool::Sketch => Box::new(SketchTool),
            Tool::Extrude => Box::new(ExtrudeTool),
            Tool::Revolve => Box::new(RevolveTool),
            Tool::Fillet => Box::new(FilletTool),
            Tool::Chamfer => Box::new(ChamferTool),
            Tool::Shell => Box::new(ShellTool),
            Tool::Hole => Box::new(HoleTool),
            Tool::Measure => Box::new(MeasureTool),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ThemePref {
    System,
    Light,
    Dark,
}

/// Apple-like palette (macOS system colors). Semantic names only.
#[derive(Clone, Copy)]
struct Pal {
    toolbar: Hsla,
    sidebar: Hsla,
    inspector: Hsla,
    text: Hsla,
    text2: Hsla,
    text3: Hsla,
    sep: Hsla,
    hover: Hsla,
    accent: Hsla,
    on_accent: Hsla,
    seg_track: Hsla,
    seg_thumb: Hsla,
    ok: Hsla,
}

impl Pal {
    fn get(dark: bool) -> Self {
        if dark {
            Pal {
                toolbar: rgba(0x2c2c30e8).into(),
                sidebar: rgba(0x28282cc0).into(),
                inspector: rgb(0x242427).into(),
                text: rgb(0xf5f5f7).into(),
                text2: rgb(0x98989d).into(),
                text3: rgb(0x636366).into(),
                sep: rgba(0xffffff17).into(),
                hover: rgba(0xffffff12).into(),
                accent: rgb(0x0a84ff).into(),
                on_accent: rgb(0xffffff).into(),
                seg_track: rgba(0xffffff14).into(),
                seg_thumb: rgba(0xffffff2e).into(),
                ok: rgb(0x30d158).into(),
            }
        } else {
            Pal {
                toolbar: rgba(0xf6f6f8eb).into(),
                sidebar: rgba(0xeeeef2c8).into(),
                inspector: rgb(0xf6f6f8).into(),
                text: rgb(0x1d1d1f).into(),
                text2: rgb(0x6e6e73).into(),
                text3: rgb(0xaeaeb2).into(),
                sep: rgba(0x0000001a).into(),
                hover: rgba(0x0000000d).into(),
                accent: rgb(0x007aff).into(),
                on_accent: rgb(0xffffff).into(),
                seg_track: rgba(0x0000000f).into(),
                seg_thumb: rgb(0xffffff).into(),
                ok: rgb(0x28a745).into(),
            }
        }
    }
}

struct TreeItem {
    label: &'static str,
    icon: Lucide,
    depth: usize,
    parent: Option<usize>,
}

const TREE: [TreeItem; 10] = [
    TreeItem { label: "Bracket v3", icon: Lucide::FileBox, depth: 0, parent: None },
    TreeItem { label: "Origin", icon: Lucide::Axis3d, depth: 1, parent: Some(0) },
    TreeItem { label: "Sketches", icon: Lucide::Folder, depth: 1, parent: Some(0) },
    TreeItem { label: "Base profile", icon: Lucide::PencilLine, depth: 2, parent: Some(2) },
    TreeItem { label: "Mounting holes", icon: Lucide::PencilLine, depth: 2, parent: Some(2) },
    TreeItem { label: "Bodies", icon: Lucide::Boxes, depth: 1, parent: Some(0) },
    TreeItem { label: "Body 1", icon: Lucide::Box, depth: 2, parent: Some(5) },
    TreeItem { label: "Features", icon: Lucide::Layers, depth: 1, parent: Some(0) },
    TreeItem { label: "Extrude 1", icon: Lucide::ArrowUpFromLine, depth: 2, parent: Some(7) },
    TreeItem { label: "Fillet 1", icon: Lucide::SquareRoundCorner, depth: 2, parent: Some(7) },
];

pub const FIELD_NAMES: [&str; 4] = ["Width", "Depth", "Height", "Fillet radius"];

struct Scrub {
    field: usize,
    start_x: Pixels,
    start_val: f64,
}

pub struct Workspace {
    focus: FocusHandle,
    pub tool: Tool,
    mode: usize,
    theme_pref: ThemePref,
    dark: bool,
    selected: usize,
    expanded: [bool; 10],
    pub values: [f64; 4],
    fields: Vec<Entity<InputState>>,
    scrub: Option<Scrub>,
    /// Bounds of each field's scrub label (window coordinates), for the self-test.
    pub scrub_bounds: Rc<[Cell<Bounds<Pixels>>; 4]>,
    pub sidebar_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub viewport: Entity<Viewport>,
    command: Entity<CommandState>,
    pub palette_opens: u32,
}

impl Workspace {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme_pref = match std::env::var("THEME").as_deref() {
            Ok("light") => ThemePref::Light,
            Ok("dark") => ThemePref::Dark,
            _ => ThemePref::System,
        };
        let dark = Self::resolve_dark(theme_pref, window);
        let start_ms = process_start_unix_ms();
        let viewport = cx.new(|cx| Viewport::new(dark, start_ms, window, cx));
        let values = [40.0, 30.0, 20.0, 3.0];
        let fields = values
            .iter()
            .map(|v| cx.new(|cx| InputState::new(window, cx).default_value(format!("{v:.2}"))))
            .collect::<Vec<_>>();
        for (i, f) in fields.iter().enumerate() {
            cx.subscribe(f, move |this: &mut Self, state, ev: &gpui_component::input::InputEvent, cx| {
                if let gpui_component::input::InputEvent::Change = ev {
                    if let Ok(v) = state.read(cx).value().trim().parse::<f64>() {
                        this.values[i] = v;
                    }
                }
            })
            .detach();
        }
        let command = cx.new(|cx| CommandState::new(window, cx));
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.theme_pref == ThemePref::System {
                this.apply_theme(window, cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        let mut this = Self {
            focus,
            tool: Tool::Select,
            mode: 0,
            theme_pref,
            dark,
            selected: 8,
            expanded: [true; 10],
            values,
            fields,
            scrub: None,
            scrub_bounds: Rc::new(Default::default()),
            sidebar_bounds: Rc::new(Cell::new(Bounds::default())),
            viewport,
            command,
            palette_opens: 0,
        };
        this.apply_theme(window, cx);
        this.focus.focus(window, cx);
        if std::env::var("SELFTEST").as_deref() == Ok("1") {
            selftest::start(cx.entity().downgrade(), window, cx);
        }
        if let Some(secs) = std::env::var("RUN_SECS").ok().and_then(|s| s.parse::<f32>().ok()) {
            let vp = this.viewport.clone();
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs_f32(secs)).await;
                cx.update(|cx| {
                    eprintln!("==== SUMMARY ==== {}", vp.read(cx).summary());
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
            ThemePref::System => ThemeMode::from(window.appearance()).is_dark(),
        }
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = Self::resolve_dark(self.theme_pref, window);
        self.dark = dark;
        Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, Some(window), cx);
        let p = Pal::get(dark);
        // Retune gpui-component's theme toward macOS: SF, 13 pt, system accent, softer radii.
        Theme::update(cx, |t| {
            t.font_family = ".SystemUIFont".into();
            t.font_size = px(13.);
            t.radius = px(6.);
            t.radius_lg = px(10.);
            t.shadow = false;
            t.colors.primary = p.accent;
            t.colors.ring = p.accent.opacity(0.5);
            t.colors.selection = p.accent.opacity(0.3);
            t.colors.caret = p.accent;
            t.colors.border = p.sep;
            t.colors.input = p.sep;
            t.colors.foreground = p.text;
            t.colors.muted_foreground = p.text2;
            t.colors.accent = p.hover;
            t.colors.accent_foreground = p.text;
            t.colors.background = if dark { rgb(0x1c1c1e).into() } else { rgb(0xffffff).into() };
            t.colors.popover = if dark { rgb(0x2c2c2e).into() } else { rgb(0xffffff).into() };
        });
        self.viewport.update(cx, |v, cx| v.set_dark(dark, cx));
        cx.notify();
    }

    pub fn field_text(&self, i: usize, cx: &App) -> String {
        self.fields[i].read(cx).value().to_string()
    }

    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tool = tool;
        cx.notify();
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        self.palette_opens += 1;
        let state = self.command.clone();
        let first = Cell::new(true);
        let ws = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                state.update(cx, |s, cx| s.focus(window, cx));
            }
            let state = state.clone();
            let ws = ws.clone();
            dialog.close_button(false).w(px(560.)).p_0().content(move |content, _, _| {
                let ws = ws.clone();
                content.child(
                    Command::new(&state)
                        .bordered(false)
                        .placeholder("Search tools and commands…")
                        .items(Tool::ALL.iter().map(|t| {
                            CommandItem::new().label(t.name()).icon(Icon::new(t.icon())).action(t.action())
                        }))
                        .item(CommandItem::new().label("Toggle appearance").icon(Icon::new(Lucide::SunMoon)))
                        .on_confirm(move |_, window, cx| {
                            let _ = ws.update(cx, |_, _| {});
                            window.close_dialog(cx);
                        }),
                )
            })
        });
    }

    fn update_scrub(&mut self, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = &self.scrub {
            let dx = f64::from(f32::from(x - s.start_x));
            let v = (s.start_val + dx * 0.1).max(0.0);
            let v = (v * 10.0).round() / 10.0;
            let i = s.field;
            if (v - self.values[i]).abs() > 1e-9 {
                self.values[i] = v;
                self.fields[i].update(cx, |st, cx| st.set_value(format!("{v:.2}"), window, cx));
                cx.notify();
            }
        }
    }

    // ---------- view pieces ----------

    fn toolbar(&self, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = div()
            .id("tools")
            .role(Role::Toolbar)
            .aria_label("Modeling tools")
            .flex()
            .items_center()
            .gap(px(2.))
            .children(Tool::ALL.iter().map(|&t| {
                let a = t.action();
                Button::new(SharedString::from(format!("tool-{}", t.name())))
                    .icon(Icon::new(t.icon()))
                    .ghost()
                    .selected(self.tool == t)
                    .accessibility_label(t.name())
                    .tooltip_with_action(t.name(), &*a, Some("Workspace"))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tool(t, cx)))
                    .w(px(34.))
                    .h(px(30.))
                    .rounded(px(7.))
            }));

        let seg_labels = ["Model", "Sketch", "Print"];
        let segmented = div()
            .id("mode")
            .role(Role::RadioGroup)
            .aria_label("Workspace mode")
            .flex()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(p.seg_track)
            .children(seg_labels.iter().enumerate().map(|(i, l)| {
                let sel = self.mode == i;
                div()
                    .id(("seg", i))
                    .role(Role::RadioButton)
                    .aria_label(*l)
                    .aria_selected(sel)
                    .px(px(14.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .font_weight(if sel { gpui::FontWeight::MEDIUM } else { gpui::FontWeight::NORMAL })
                    .text_color(if sel { p.text } else { p.text2 })
                    .when(sel, |d| d.bg(p.seg_thumb).shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., if self.dark { 0.4 } else { 0.12 }),
                        offset: point(px(0.), px(1.)),
                        blur_radius: px(2.),
                        spread_radius: px(0.),
                        inset: false,
                    }]))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mode = i;
                        cx.notify();
                    }))
                    .child(*l)
            }));

        let theme_seg = div()
            .id("theme")
            .role(Role::RadioGroup)
            .aria_label("Appearance")
            .flex()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(p.seg_track)
            .children([(ThemePref::System, Lucide::SunMoon, "Match system"), (ThemePref::Light, Lucide::Sun, "Light"), (ThemePref::Dark, Lucide::Moon, "Dark")].into_iter().map(
                |(pref, icon, label)| {
                    let sel = self.theme_pref == pref;
                    Button::new(SharedString::from(format!("theme-{label}")))
                        .icon(Icon::new(icon))
                        .ghost()
                        .xsmall()
                        .selected(sel)
                        .accessibility_label(label)
                        .tooltip(label)
                        .w(px(28.))
                        .h(px(24.))
                        .rounded(px(6.))
                        .when(sel, |b| b.bg(p.seg_thumb))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.theme_pref = pref;
                            this.apply_theme(window, cx);
                        }))
                },
            ));

        let search = div()
            .id("palette-button")
            .role(Role::Button)
            .aria_label("Command palette")
            .aria_keyshortcuts("Command+K")
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(200.))
            .h(px(28.))
            .px(px(10.))
            .rounded(px(7.))
            .bg(p.seg_track)
            .text_size(px(12.))
            .text_color(p.text2)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.open_palette(window, cx)))
            .child(Icon::new(Lucide::Search).size(px(13.)).text_color(p.text2))
            .child(div().flex_1().child("Search"))
            .child(div().text_size(px(11.)).text_color(p.text3).child("⌘K"));

        div()
            .id("toolbar")
            .h(px(52.))
            .w_full()
            .flex()
            .items_center()
            .bg(p.toolbar)
            .border_b_1()
            .border_color(p.sep)
            .on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            // Traffic lights + document title, aligned with the sidebar.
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
                            .child(div().text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.text).child("Bracket v3"))
                            .child(div().text_size(px(11.)).text_color(p.text2).child("Edited")),
                    ),
            )
            .child(div().pl(px(12.)).child(tools))
            .child(div().flex_1())
            .child(segmented)
            .child(div().flex_1())
            .child(div().flex().items_center().gap(px(10.)).pr(px(14.)).child(search).child(theme_seg))
    }

    fn sidebar(&self, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = |i: usize| -> bool {
            let mut cur = TREE[i].parent;
            while let Some(par) = cur {
                if !self.expanded[par] {
                    return false;
                }
                cur = TREE[par].parent;
            }
            true
        };
        let has_children = |i: usize| TREE.iter().any(|t| t.parent == Some(i));
        let sb = self.sidebar_bounds.clone();
        div()
            .id("sidebar")
            .relative()
            .w(px(240.))
            .h_full()
            .flex()
            .flex_col()
            .bg(p.sidebar)
            .border_r_1()
            .border_color(p.sep)
            .px(px(10.))
            .pt(px(10.))
            .child(canvas(move |b, _, _| sb.set(b), |_, _, _, _| {}).absolute().size_full())
            .child(
                div()
                    .px(px(8.))
                    .pb(px(6.))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text3)
                    .child("Browser"),
            )
            .child(
                div().id("tree").role(Role::Tree).aria_label("Model browser").flex().flex_col().gap(px(1.)).children(
                    (0..TREE.len()).filter(|&i| visible(i)).map(|i| {
                        let it = &TREE[i];
                        let sel = self.selected == i;
                        let fg = if sel { p.on_accent } else { p.text };
                        let icon_fg = if sel { p.on_accent } else { p.accent };
                        let kids = has_children(i);
                        let exp = self.expanded[i];
                        div()
                            .id(("tree-item", i))
                            .role(Role::TreeItem)
                            .aria_label(it.label)
                            .aria_selected(sel)
                            .aria_level(it.depth + 1)
                            .when(kids, |d| d.aria_expanded(exp))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .pl(px(4. + it.depth as f32 * 14.))
                            .pr(px(8.))
                            .rounded(px(6.))
                            .text_size(px(13.))
                            .text_color(fg)
                            .when(sel, |d| d.bg(p.accent))
                            .when(!sel, |d| d.hover(|s| s.bg(p.hover)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = i;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .id(("disclosure", i))
                                    .w(px(14.))
                                    .flex()
                                    .justify_center()
                                    .when(kids, |d| {
                                        d.child(
                                            Icon::new(if exp { Lucide::ChevronDown } else { Lucide::ChevronRight })
                                                .size(px(11.))
                                                .text_color(if sel { p.on_accent } else { p.text3 }),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.expanded[i] = !this.expanded[i];
                                            cx.stop_propagation();
                                            cx.notify();
                                        }))
                                    }),
                            )
                            .child(Icon::new(it.icon).size(px(15.)).text_color(icon_fg))
                            .child(div().flex_1().truncate().child(it.label))
                    }),
                ),
            )
    }

    fn inspector(&self, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let section = |title: &'static str| {
            div()
                .pt(px(16.))
                .pb(px(8.))
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.text3)
                .child(title)
        };
        let fields = (0..4).map(|i| {
            let sb = self.scrub_bounds.clone();
            let scrubbing = self.scrub.as_ref().is_some_and(|s| s.field == i);
            div()
                .flex()
                .items_center()
                .h(px(30.))
                .gap(px(10.))
                .child(
                    div()
                        .id(("scrub", i))
                        .relative()
                        .w(px(92.))
                        .h_full()
                        .flex()
                        .items_center()
                        .text_size(px(12.))
                        .text_color(if scrubbing { p.accent } else { p.text2 })
                        .cursor(gpui::CursorStyle::ResizeLeftRight)
                        .role(Role::Label)
                        .aria_label(format!("{} (drag to adjust)", FIELD_NAMES[i]))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                this.scrub = Some(Scrub { field: i, start_x: e.position.x, start_val: this.values[i] });
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(canvas(move |b, _, _| sb[i].set(b), |_, _, _, _| {}).absolute().size_full())
                        .child(FIELD_NAMES[i]),
                )
                .child(
                    div().flex_1().child(
                        NumberInput::new(&self.fields[i])
                            .small()
                            .accessibility_label(FIELD_NAMES[i])
                            .suffix(div().text_size(px(11.)).text_color(p.text3).child("mm")),
                    ),
                )
        });
        let spec = |k: &'static str, v: String| {
            div()
                .flex()
                .justify_between()
                .h(px(22.))
                .items_center()
                .text_size(px(12.))
                .child(div().text_color(p.text2).child(k))
                .child(div().text_color(p.text).child(v))
        };
        let [w, d, h, r] = self.values;
        let vol_mm3 = w * d * h - (4.0 - std::f64::consts::PI) * r * r * h;
        div()
            .id("inspector")
            .w(px(280.))
            .h_full()
            .flex()
            .flex_col()
            .bg(p.inspector)
            .border_l_1()
            .border_color(p.sep)
            .px(px(16.))
            .pt(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(28.))
                            .rounded(px(7.))
                            .bg(p.accent.opacity(0.14))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(Lucide::ArrowUpFromLine).size(px(15.)).text_color(p.accent)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.text).child("Extrude 1"))
                            .child(div().text_size(px(11.)).text_color(p.text2).child("Feature · Base profile")),
                    ),
            )
            .child(section("DIMENSIONS"))
            .children(fields)
            .child(div().mt(px(14.)).h(px(1.)).bg(p.sep))
            .child(section("SPECIFICATIONS"))
            .child(spec("Bounding box", format!("{w:.0} × {d:.0} × {h:.0} mm")))
            .child(spec("Volume", format!("{:.2} cm³", vol_mm3 / 1000.0)))
            .child(spec("Weight (PLA)", format!("{:.1} g", vol_mm3 / 1000.0 * 1.24)))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .h(px(22.))
                    .items_center()
                    .text_size(px(12.))
                    .child(div().text_color(p.text2).child("Printability"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_color(p.ok)
                            .child(Icon::new(Lucide::Check).size(px(12.)))
                            .child("Fits build plate"),
                    ),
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
        let p = Pal::get(self.dark);
        let ws = cx.entity();
        let scrubbing = self.scrub.is_some();
        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .text_color(p.text)
            .on_action(cx.listener(|t, _: &SelectTool, _, cx| t.set_tool(Tool::Select, cx)))
            .on_action(cx.listener(|t, _: &SketchTool, _, cx| t.set_tool(Tool::Sketch, cx)))
            .on_action(cx.listener(|t, _: &ExtrudeTool, _, cx| t.set_tool(Tool::Extrude, cx)))
            .on_action(cx.listener(|t, _: &RevolveTool, _, cx| t.set_tool(Tool::Revolve, cx)))
            .on_action(cx.listener(|t, _: &FilletTool, _, cx| t.set_tool(Tool::Fillet, cx)))
            .on_action(cx.listener(|t, _: &ChamferTool, _, cx| t.set_tool(Tool::Chamfer, cx)))
            .on_action(cx.listener(|t, _: &ShellTool, _, cx| t.set_tool(Tool::Shell, cx)))
            .on_action(cx.listener(|t, _: &HoleTool, _, cx| t.set_tool(Tool::Hole, cx)))
            .on_action(cx.listener(|t, _: &MeasureTool, _, cx| t.set_tool(Tool::Measure, cx)))
            .on_action(cx.listener(|t, _: &OpenPalette, window, cx| t.open_palette(window, cx)))
            .child(self.toolbar(p, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(p, cx))
                    .child(div().flex_1().h_full().child(self.viewport.clone()))
                    .child(self.inspector(p, cx)),
            )
            // While scrubbing, follow the mouse anywhere in the window (even over the viewport).
            .when(scrubbing, |d| {
                d.child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let ws1 = ws.clone();
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                                if phase == gpui::DispatchPhase::Bubble {
                                    ws1.update(cx, |this, cx| this.update_scrub(e.position.x, window, cx));
                                }
                            });
                            let ws2 = ws.clone();
                            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                if phase == gpui::DispatchPhase::Bubble {
                                    ws2.update(cx, |this, cx| {
                                        this.scrub = None;
                                        cx.notify();
                                    });
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
    }
}

fn main() {
    let app = gpui_platform::application().with_assets(AppAssets);
    app.run(|cx: &mut App| {
        gpui_component::init(cx);
        let mut bindings = vec![KeyBinding::new("cmd-k", OpenPalette, Some("Workspace"))];
        for t in Tool::ALL {
            let key = t.key().0;
            bindings.push(match t {
                Tool::Select => KeyBinding::new(key, SelectTool, Some("Workspace && !Input")),
                Tool::Sketch => KeyBinding::new(key, SketchTool, Some("Workspace && !Input")),
                Tool::Extrude => KeyBinding::new(key, ExtrudeTool, Some("Workspace && !Input")),
                Tool::Revolve => KeyBinding::new(key, RevolveTool, Some("Workspace && !Input")),
                Tool::Fillet => KeyBinding::new(key, FilletTool, Some("Workspace && !Input")),
                Tool::Chamfer => KeyBinding::new(key, ChamferTool, Some("Workspace && !Input")),
                Tool::Shell => KeyBinding::new(key, ShellTool, Some("Workspace && !Input")),
                Tool::Hole => KeyBinding::new(key, HoleTool, Some("Workspace && !Input")),
                Tool::Measure => KeyBinding::new(key, MeasureTool, Some("Workspace && !Input")),
            });
        }
        cx.bind_keys(bindings);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Bracket v3".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(18.), px(19.))),
                }),
                window_background: WindowBackgroundAppearance::Blurred,
                ..Default::default()
            },
            |window, cx| {
                let ws = cx.new(|cx| Workspace::new(window, cx));
                cx.new(|cx| Root::new(ws, window, cx))
            },
        )
        .detach();
        cx.activate(true);
    });
}
