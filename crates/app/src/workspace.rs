//! The main window: toolbar stub, a side panel stub, and the 3D viewport.

use crate::app_state::{self, AppState, SettingsHandle};
use crate::commands::registry::{
    FocusNextRegion, FocusPrevRegion, ToggleInspector, ToggleSidebar, ToggleTimeline, ZoomToFit,
};
use crate::inspector::InspectorState;
use crate::native::{self, DisplayOptionsObserver};
use crate::perf;
use crate::selftest;
use crate::theme_follow::{self, ThemeFollow};
use crate::toolbar;
use crate::viewport::{Viewport, ViewportEvent};
use cad_ui::inspector::InspectorPanel;
use cad_ui::menu::{ContextMenu, MenuEvent};
use cad_ui::model::{
    InspectorEvent, RowKey, SelectMode, TimelineModel, TreeEvent, fixtures::Fixture,
};
use cad_ui::palette::{CommandPalette, PaletteEvent};
use cad_ui::shell::{
    self, Layout, LayoutRequest, Panel, PanelIntent, Region, RegionBounds, Shell, ShellEvent,
    ShellFocus,
};
use cad_ui::theme;
use cad_ui::theme::TypeStyle as _;
use cad_ui::timeline::Timeline;
use cad_ui::toast::{self, ToastEvent, ToastStack};
use cad_ui::tokens::{self, Material};
use cad_ui::toolbar::ToolbarNav;
use cad_ui::tree::Tree;
use cad_ui::widgets;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Pixels,
    Point, Render, Styled, Subscription, WeakEntity, Window, WindowBackgroundAppearance, div,
    prelude::*, px,
};
use std::rc::Rc;

pub use crate::settings::ThemePref;

pub struct Workspace {
    /// Roving focus of the toolbar buttons (one Tab stop, arrow keys between buttons).
    toolbar_nav: ToolbarNav,
    focus: FocusHandle,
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
    /// The appearance a test has forced (see `simulate_appearance`).
    #[cfg(test)]
    forced_appearance: Option<gpui::WindowAppearance>,
    _display_options: Option<DisplayOptionsObserver>,
    pub viewport: Entity<Viewport>,
    /// Per-window application state: the document name, panel layout and text-input focus flag.
    pub app: Entity<AppState>,
    shell_focus: ShellFocus,
    /// Where each region was last painted (SELFTEST reads it).
    pub region_bounds: RegionBounds,
    last_window_title: String,
    text_input_watch: app_state::TextInputWatch,
    /// What the menu bar was last built from; it is rebuilt when this changes.
    menu_inputs: Option<MenuInputs>,
    _app_subscription: Subscription,
    /// The open command palette, if any (task 2.30).
    palette: Option<OpenPalette>,
    /// The open context menu, if any (task 2.28).
    menu: Option<OpenMenu>,
    /// The inspector view (it keeps the number fields between frames).
    inspector: Entity<InspectorPanel>,
    /// What the inspector shows and the user's edits to it (a UI fixture in Phase 2).
    inspector_state: InspectorState,
    /// The pending save of the window's frame (dropped, so cancelled, by a newer change).
    frame_task: Option<gpui::Task<()>>,
    /// The feature steps under the viewport (a fixture until documents exist).
    timeline: TimelineModel,
    _selection_subscription: Subscription,
    _inspector_subscription: Subscription,
    /// The toast stack, fed from the app state's queue on every frame.
    toasts: Entity<ToastStack>,
    _toast_subscription: Subscription,
    _viewport_subscription: Subscription,
}

/// Where focus was when the palette or a context menu took it.
struct ReturnFocus {
    /// `None`: nothing was focused.
    handle: Option<gpui::WeakFocusHandle>,
    /// The region that held focus, so a region that has gone meanwhile isn't focused.
    region: Option<Region>,
}

/// An open context menu and where focus goes when it closes.
struct OpenMenu {
    view: Entity<ContextMenu>,
    return_focus: ReturnFocus,
    _subscription: Subscription,
}

/// An open command palette and where focus goes when it closes.
struct OpenPalette {
    view: Entity<CommandPalette>,
    return_focus: ReturnFocus,
    _subscription: Subscription,
}

/// The main window's workspace, so `app.*` commands (global listeners) can reach it.
struct MainWindow {
    handle: gpui::AnyWindowHandle,
    workspace: WeakEntity<Workspace>,
}

impl gpui::Global for MainWindow {}

/// The last `app.*` command the sink ran, and how many it has run. SELFTEST reads it to check
/// that a menu item reached the global listener when the command's effect arrives with a later
/// task (palette 2.30, settings window 2.34).
#[derive(Default, Clone, Copy, Debug)]
pub struct AppCommandLog {
    /// The most recent `app.*` command the sink received.
    pub last: Option<crate::commands::CommandId>,
    /// How many `app.*` commands the sink has received since launch (saturating).
    pub runs: u64,
}

/// Everything the menu bar is built from (task 2.31): the checked theme, which panels are on
/// screen (Show/Hide titles), and which commands are `Hidden`.
#[derive(Clone, PartialEq, Eq, Debug)]
struct MenuInputs {
    theme: ThemePref,
    shown: [bool; 3],
    hidden: Vec<bool>,
}

/// Whether `id` is a document window (the main window in Phase 2). The app quits when the last
/// one closes; other windows (Settings, About) don't keep it running on their own.
pub fn is_document_window(cx: &App, id: gpui::WindowId) -> bool {
    cx.try_global::<MainWindow>()
        .is_some_and(|m| m.handle.window_id() == id)
}

/// Quits (through `quit`) when a document window closes. Phase 2 has one, the main window: the
/// app doesn't stay running with no document and no way to open one. Closing Settings or the
/// About panel doesn't count. Phase 7 (documents) revisits this.
pub fn install_quit_rule(cx: &mut App, quit: impl Fn(&mut App) + 'static) {
    cx.on_window_closed(move |cx, id| {
        if is_document_window(cx, id) {
            quit(cx);
        }
    })
    .detach();
}

impl gpui::Global for AppCommandLog {}

/// The appearance the main window shows: the chosen preference and whether it resolves to dark.
/// Without a main window (tests) it is the saved preference resolved against the system.
pub fn current_look(cx: &App) -> (ThemePref, bool) {
    if let Some(ws) = cx
        .try_global::<MainWindow>()
        .and_then(|m| m.workspace.upgrade())
    {
        let w = ws.read(cx);
        return (w.theme_pref, w.dark);
    }
    let pref =
        crate::settings::app::global(cx).map_or(ThemePref::System, |m| m.read(cx).settings().theme);
    (
        pref,
        theme_follow::resolve_dark(pref, cx.window_appearance()),
    )
}

/// The display the main window is on (`None` without one).
pub fn main_display(cx: &mut App) -> Option<gpui::DisplayId> {
    let handle = cx.try_global::<MainWindow>()?.handle;
    handle
        .update(cx, |_, window, cx| window.display(cx).map(|d| d.id()))
        .ok()?
}

/// The theme command that matches a preference (the checked item in View > Appearance).
pub fn theme_command(pref: ThemePref) -> &'static str {
    match pref {
        ThemePref::System => "app.theme_system",
        ThemePref::Light => "app.theme_light",
        ThemePref::Dark => "app.theme_dark",
    }
}

/// What an `app.*` command does to the main window.
enum WindowEffect {
    Theme(ThemePref),
    /// Open the palette; `toggle` closes it when it is already open (cmd-K, not Help).
    Palette {
        toggle: bool,
    },
}

/// The sink for the `app.*` global commands (ADR 0008). The theme commands change the main
/// window's theme, About shows the standard panel, the palette commands open or close the
/// command palette, and the settings command opens (or focuses) the Settings window.
pub fn app_command_sink() -> crate::commands::global::CommandSink {
    Rc::new(|id, cx| {
        {
            let log = cx.default_global::<AppCommandLog>();
            log.last = Some(id);
            log.runs = log.runs.saturating_add(1);
        }
        let effect = match id.as_str() {
            "app.theme_system" => WindowEffect::Theme(ThemePref::System),
            "app.theme_light" => WindowEffect::Theme(ThemePref::Light),
            "app.theme_dark" => WindowEffect::Theme(ThemePref::Dark),
            "app.command_palette" => WindowEffect::Palette { toggle: true },
            "app.keyboard_shortcuts" => WindowEffect::Palette { toggle: false },
            "app.settings" => {
                // Opening a window can't happen while GPUI is updating the key window.
                cx.defer(crate::settings_window::open_or_focus);
                return;
            }
            "app.about" => {
                // Outside the app borrow, like the other AppKit window calls (ADR 0008 note).
                cx.spawn(async move |_| {
                    native::show_about_panel(crate::identity::APP_NAME, env!("CARGO_PKG_VERSION"));
                })
                .detach();
                return;
            }
            _ => return,
        };
        let Some((handle, ws)) = cx
            .try_global::<MainWindow>()
            .map(|m| (m.handle, m.workspace.clone()))
        else {
            return;
        };
        // Deferred: an action dispatched from the menu bar or a keystroke runs while GPUI is
        // updating the key window, and updating that same window here would fail (silently).
        cx.defer(move |cx| {
            let updated = handle.update(cx, |_, window, cx| {
                ws.update(cx, |w, cx| match effect {
                    WindowEffect::Theme(pref) => w.set_theme_pref(pref, window, cx),
                    WindowEffect::Palette { toggle } => w.open_palette(toggle, window, cx),
                })
            });
            if let Err(e) = updated.and_then(|inner| inner) {
                eprintln!("`{id}`: the main window could not be updated: {e}");
            }
        });
    })
}

impl Workspace {
    /// Test hook: the toast stack, to check that it re-synced with the queue.
    #[cfg(test)]
    pub(crate) fn toast_stack(&self) -> Entity<ToastStack> {
        self.toasts.clone()
    }

    /// Test hook: the sidebar's focus handle (anything but the viewport will do).
    #[cfg(test)]
    pub(crate) fn sidebar_focus(&self) -> FocusHandle {
        self.shell_focus.sidebar.clone()
    }

    #[allow(clippy::too_many_lines)]
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme_pref = match std::env::var("THEME").as_deref() {
            Ok("light") => ThemePref::Light,
            Ok("dark") => ThemePref::Dark,
            _ => crate::settings::app::global(cx)
                .map_or(ThemePref::System, |m| m.read(cx).settings().theme),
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
            this.appearance_changed(window, cx);
        })
        .detach();
        // The panel layout depends on the window size (collapse rules), so a resize re-renders.
        // The window's frame is remembered (debounced by the settings model) and restored at the
        // next launch (`window_frame`).
        cx.observe_window_bounds(window, |this, window, cx| {
            this.remember_frame(window, cx);
            cx.notify();
        })
        .detach();
        // GPUI updates the window's display after its bounds, so a one-step move to another
        // display would pair the new position with the old display: save again once it is known.
        cx.observe_window_display(window, |this, window, cx| this.remember_frame(window, cx))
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
        // `SIDEBAR_FIXTURE=typical|error` shows a UI fixture in the sidebar and the timeline (there is
        // no document in Phase 2); anything else leaves them empty.
        let fixture = match std::env::var("SIDEBAR_FIXTURE").as_deref() {
            Ok("typical") => Fixture::Typical,
            Ok("error") => Fixture::Error,
            _ => Fixture::Empty,
        };
        let sidebar_tree = fixture.tree();
        let app = cx.new(|cx| AppState::with_sidebar(SettingsHandle::global(cx), sidebar_tree, cx));
        let app_subscription = cx.observe(&app, |_, _, cx| cx.notify());
        // The sidebar tree (and later the viewport and inspector) redraw on selection changes.
        let selection = app.read(cx).selection.clone();
        // (A selection change ends a scrub preview too: the inspector panel sends the
        // `PreviewEnd` for the row that goes away.)
        let selection_subscription = cx.observe(&selection, |_, _, cx| cx.notify());
        let inspector = cx.new(|_| InspectorPanel::new(theme::colors(dark, Material::Translucent)));
        let inspector_subscription = cx.subscribe_in(
            &inspector,
            window,
            |this, _, event: &InspectorEvent, _, cx| {
                if this.inspector_state.apply(event) {
                    cx.notify();
                }
            },
        );
        let toasts = cx.new(|_| ToastStack::new(theme::colors(dark, Material::Translucent)));
        let toast_subscription = cx.subscribe(&toasts, |this, _, event: &ToastEvent, cx| {
            // An action also closes its toast. No Phase 2 toast has one: the first that does
            // (Undo, Phase 5) runs it here.
            let (ToastEvent::Dismiss(id) | ToastEvent::Action(id)) = *event;
            this.app.update(cx, |app, cx| app.dismiss_toast(id, cx));
        });
        // A failed geometry build becomes the "model build failed" error toast.
        let viewport_subscription = cx.subscribe(
            &viewport,
            |this, _, event: &ViewportEvent, cx| match event {
                ViewportEvent::GeometryFailed { .. } => {
                    this.app.update(cx, |app, cx| {
                        app.report_geometry_failure(cx);
                    });
                }
            },
        );
        let mut this = Self {
            toolbar_nav: ToolbarNav::new(),
            focus: cx.focus_handle(),
            theme_pref,
            dark,
            material: Material::Translucent,
            material_refreshes: 0,
            forced_reduce_transparency,
            forced_reduce_motion,
            #[cfg(test)]
            forced_appearance: None,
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
            menu_inputs: None,
            palette: None,
            menu: None,
            _app_subscription: app_subscription,
            inspector,
            inspector_state: InspectorState::new(fixture.inspector()),
            frame_task: None,
            timeline: fixture.timeline(),
            _selection_subscription: selection_subscription,
            _inspector_subscription: inspector_subscription,
            toasts,
            _toast_subscription: toast_subscription,
            _viewport_subscription: viewport_subscription,
        };
        cx.set_global(MainWindow {
            handle: window.window_handle(),
            workspace: cx.weak_entity(),
        });
        this.refresh_display_options(window, cx);
        this.focus.focus(window, cx);
        if selftest {
            selftest::start(cx.entity().downgrade(), window, cx);
        } else if selftest::relaunch_requested() {
            selftest::relaunch_report(cx.entity().downgrade(), window, cx);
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

    /// The Mac's appearance changed: under `System` the theme follows it. An explicit choice
    /// ignores it.
    fn appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.theme_pref == ThemePref::System {
            self.apply_theme(window, cx);
        }
    }

    /// Test seam: the headless test platform cannot change a window's appearance, so a test
    /// states it and then runs the same path the platform's appearance notification does.
    #[cfg(test)]
    pub fn simulate_appearance(
        &mut self,
        appearance: gpui::WindowAppearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forced_appearance = Some(appearance);
        self.appearance_changed(window, cx);
    }

    /// The window's appearance (a test may have forced it, see [`Self::simulate_appearance`]).
    #[cfg_attr(not(test), allow(clippy::unused_self))]
    fn appearance(&self, window: &Window) -> gpui::WindowAppearance {
        #[cfg(test)]
        if let Some(forced) = self.forced_appearance {
            return forced;
        }
        window.appearance()
    }

    /// Saves the window's frame to the settings once it has kept still for
    /// [`crate::window_frame::SETTLE`] (a newer change restarts the wait).
    fn remember_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.frame_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(crate::window_frame::SETTLE)
                .await;
            // The window may have closed meanwhile: then there is nothing to save.
            let _ = this.update_in(cx, |_, window, cx| {
                let Some(frame) = crate::window_frame::frame_to_save(window, cx) else {
                    return;
                };
                if let Some(settings) = crate::settings::app::global(cx) {
                    settings.update(cx, |m, cx| m.change(cx, |s| s.window_frame = Some(frame)));
                }
            });
        }));
    }

    pub fn set_theme_pref(&mut self, pref: ThemePref, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_pref = pref;
        if let Some(settings) = crate::settings::app::global(cx) {
            settings.update(cx, |m, cx| m.change(cx, |s| s.theme = pref));
        }
        self.apply_theme(window, cx);
        // The menu bar's check mark follows on the next render (`sync_menus`).
        cx.notify();
    }

    /// Whether the command palette is open.
    pub fn palette_open(&self) -> bool {
        self.palette.is_some()
    }

    /// The open command palette (tests and SELFTEST read it).
    pub fn palette(&self) -> Option<&Entity<CommandPalette>> {
        self.palette.as_ref().map(|p| &p.view)
    }

    /// `app.command_palette` (`toggle`) and `app.keyboard_shortcuts`: opens the palette over the
    /// window, remembering where focus was. When it is already open, `toggle` closes it only if
    /// this window is the active one; from another window (Settings) it brings this window
    /// forward with the search field focused. Without `toggle` it never closes.
    pub fn open_palette(&mut self, toggle: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was_active = window.is_window_active();
        if let Some(open) = &self.palette {
            if toggle && was_active {
                self.close_palette(window, cx);
            } else {
                let view = open.view.clone();
                window.activate_window();
                view.update(cx, |p, cx| p.focus_input(window, cx));
            }
            return;
        }
        self.close_menu(window, cx);
        // The Settings window may be key (the command is global): the palette is in this one.
        window.activate_window();
        let return_focus = self.return_focus(window, cx);
        let items = crate::commands::palette::items(self.app.read(cx), cx);
        let colors = theme::colors(self.dark, self.material);
        let view = cx.new(|cx| CommandPalette::new(items, colors, window, cx));
        let subscription = cx.subscribe_in(
            &view,
            window,
            |this, _, event: &PaletteEvent, window, cx| match event {
                PaletteEvent::Run(id) => this.run_palette_command(id, window, cx),
                PaletteEvent::Dismiss => this.close_palette(window, cx),
            },
        );
        view.update(cx, |p, cx| p.focus_input(window, cx));
        self.palette = Some(OpenPalette {
            view,
            return_focus,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn return_focus(&self, window: &Window, cx: &App) -> ReturnFocus {
        ReturnFocus {
            handle: window.focused(cx).map(|f| f.downgrade()),
            region: self.focused_region(window, cx),
        }
    }

    /// Puts focus back where it was. If that has gone meanwhile (a hidden panel, a toast that
    /// timed out) focus goes to the viewport; if nothing was focused, to the window.
    fn restore_focus(&mut self, to: ReturnFocus, window: &mut Window, cx: &mut Context<Self>) {
        let gone = to
            .region
            .is_some_and(|r| !self.layout(window, cx).is_visible(r));
        match (gone, to.handle.map(|weak| weak.upgrade())) {
            (false, None) => self.focus.focus(window, cx),
            (false, Some(Some(handle))) => window.focus(&handle, cx),
            _ => self.focus_region(Region::Viewport, window, cx),
        }
    }

    /// Closes the palette and puts focus back where it was.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.palette.take() else {
            return;
        };
        self.restore_focus(open.return_focus, window, cx);
        cx.notify();
    }

    /// The palette chose a command: close it, then dispatch the command's action the way the
    /// menu bar and a keystroke do (so the same listeners run), after the palette's own event
    /// handling has finished.
    pub(crate) fn run_palette_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The palette dims commands that can't run and ignores them, so this only matters for a
        // row that went stale while the palette was open (the command's availability changed).
        // It runs while the palette's own field still has focus, so `edit.*` commands pass here
        // even if the restored target isn't a text field; those rows were already dimmed with
        // the "needs a text field" reason when the palette opened, so they can't be chosen.
        let spec = self.runnable(id, cx);
        self.close_palette(window, cx);
        if let Some(spec) = spec {
            window.defer(cx, move |window, cx| {
                window.dispatch_action((spec.action)(), cx);
            });
        }
    }

    /// The command with this ID, if it can run now.
    fn runnable(&self, id: &str, cx: &App) -> Option<&'static crate::commands::CommandSpec> {
        crate::commands::get(id).filter(|spec| {
            (spec.availability)(self.app.read(cx)) == crate::commands::Availability::Enabled
        })
    }

    /// Test hook: the open context menu.
    #[cfg(test)]
    pub fn menu(&self) -> Option<&Entity<ContextMenu>> {
        self.menu.as_ref().map(|m| &m.view)
    }

    /// Opens the context menu of a sidebar row at `position`. A row outside the selection is
    /// selected first, as in Finder, so what the menu acts on is always what is highlighted.
    fn open_row_menu(
        &mut self,
        key: &RowKey,
        position: Point<Pixels>,
        from_keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menu(window, cx);
        let row = {
            let app = self.app.read(cx);
            let tree = app.sidebar.project(app.selection.read(cx).state());
            tree.row(key).cloned()
        };
        let Some(row) = row else {
            return;
        };
        if !row.selected {
            let select = TreeEvent::Select {
                key: key.clone(),
                mode: SelectMode::Replace,
            };
            self.handle_tree_event(&select, cx);
        }
        let layout = self.layout(window, cx);
        let shown = |id: crate::commands::CommandId| {
            crate::commands::menu::toggled_panel(id).map(|p| layout.is_open(p))
        };
        let entries =
            crate::commands::context_menu::entries(row.icon, shown, self.app.read(cx), cx);
        // The primary row may be scrolled out of sight: keep the menu beside the sidebar.
        let position = match self.region_bounds.get(Region::Sidebar) {
            Some(b) if from_keyboard => {
                Point::new(position.x, position.y.max(b.top()).min(b.bottom()))
            }
            _ => position,
        };
        let return_focus = self.return_focus(window, cx);
        let colors = theme::colors(self.dark, self.material);
        let view = cx.new(|cx| {
            ContextMenu::new(
                row.label.clone(),
                entries,
                position,
                from_keyboard,
                colors,
                window,
                cx,
            )
        });
        let subscription =
            cx.subscribe_in(&view, window, |this, _, event: &MenuEvent, window, cx| {
                let spec = match event {
                    MenuEvent::Run(id) => this.runnable(id, cx),
                    MenuEvent::Dismiss => None,
                };
                this.close_menu(window, cx);
                if let Some(spec) = spec {
                    window.defer(cx, move |window, cx| {
                        window.dispatch_action((spec.action)(), cx);
                    });
                }
            });
        self.menu = Some(OpenMenu {
            view,
            return_focus,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Closes the context menu, if one is open, and puts focus back where it was.
    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.menu.take() else {
            return;
        };
        self.restore_focus(open.return_focus, window, cx);
        cx.notify();
    }

    /// The inspector row being scrubbed (SELFTEST reads it).
    pub fn previewing(&self) -> Option<&RowKey> {
        self.inspector_state.previewing()
    }

    /// Why the selected feature failed, as the inspector shows it.
    #[cfg(test)]
    pub fn inspector_problem(&self, cx: &App) -> Option<String> {
        self.inspector.read(cx).model().problem.clone()
    }

    /// SELFTEST hook: shows a UI fixture in the sidebar, the inspector and the timeline, as
    /// `SIDEBAR_FIXTURE` does at launch.
    pub fn show_fixture(&mut self, fixture: Fixture, cx: &mut Context<Self>) {
        self.app.update(cx, |app, cx| {
            app.sidebar = crate::sidebar::SidebarState::new(fixture.tree());
            cx.notify();
        });
        self.inspector_state = InspectorState::new(fixture.inspector());
        self.timeline = fixture.timeline();
        cx.notify();
    }

    /// The appearance the user chose (View > Appearance shows it checked).
    pub fn theme_pref(&self) -> ThemePref {
        self.theme_pref
    }

    /// Rebuilds the menu bar (task 2.31) when anything it shows has changed: the theme check
    /// mark, the panel toggles' Show/Hide titles (which also change when the collapse rules hide a
    /// panel on resize), or a command's `Hidden` state. GPUI fixes titles and check marks when it
    /// builds the `NSMenu`s, so the whole bar is replaced. Runs from `render`, deferred so it never
    /// replaces the bar mid-action. GPUI keeps one boxed action per item per rebuild (16 bytes
    /// each for our unit actions); rebuilds happen only on these rare changes.
    fn sync_menus(&mut self, layout: &Layout, cx: &mut Context<Self>) {
        use crate::commands::{Availability, all, menu};
        let state = self.app.read(cx);
        let inputs = MenuInputs {
            theme: self.theme_pref,
            shown: [Panel::Sidebar, Panel::Inspector, Panel::Timeline].map(|p| layout.is_open(p)),
            hidden: all()
                .iter()
                .map(|c| (c.availability)(state) == Availability::Hidden)
                .collect(),
        };
        if self.menu_inputs.as_ref() == Some(&inputs) {
            return;
        }
        let checked = theme_command(inputs.theme);
        let hidden = inputs.hidden.clone();
        let shown = inputs.shown;
        let menus = menu::gpui_menus(
            &menu::menu_tree(|c| !all().iter().zip(&hidden).any(|(x, &h)| h && x.id == c.id)),
            |id| id.as_str() == checked,
            |id| match id.as_str() {
                "view.toggle_sidebar" => Some(shown[0]),
                "view.toggle_inspector" => Some(shown[1]),
                "view.toggle_timeline" => Some(shown[2]),
                _ => None,
            },
        );
        self.menu_inputs = Some(inputs);
        cx.defer(move |cx| {
            cx.set_menus(menus);
            native::register_help_menu(crate::commands::Category::Help.title());
        });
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
        let follow = ThemeFollow::resolve(self.theme_pref, self.appearance(window), self.material);
        self.dark = follow.dark;
        theme::apply_theme_colors(follow.dark, self.material, follow.colors, window, cx);
        self.viewport
            .update(cx, |v, cx| v.set_dark(follow.dark, cx));
        if let Some(open) = &self.menu {
            let colors = theme::colors(follow.dark, self.material);
            open.view.update(cx, |m, cx| m.set_colors(colors, cx));
        }
        if let Some(open) = &self.palette {
            open.view.update(cx, |p, cx| {
                p.set_colors(theme::colors(follow.dark, self.material), cx);
            });
        }
        crate::settings_window::theme_changed(self.theme_pref, follow.dark, cx);
        cx.notify();
    }

    /// What the toolbar needs from this window; its clicks reach the workspace through `cx`.
    fn toolbar_context<'a>(
        &'a self,
        colors: &'a theme::Colors,
        window: &Window,
        cx: &'a Context<Self>,
    ) -> toolbar::ToolbarContext<'a> {
        let layout = self.layout(window, cx);
        let weak = cx.weak_entity();
        let command_weak = weak.clone();
        toolbar::ToolbarContext {
            colors,
            nav: &self.toolbar_nav,
            app: self.app.read(cx),
            sidebar_open: layout.is_open(Panel::Sidebar),
            inspector_open: layout.is_open(Panel::Inspector),
            theme_pref: self.theme_pref,
            on_command: Rc::new(move |spec, window, cx| {
                let _ = command_weak.update(cx, |this, cx| match spec.id.as_str() {
                    "view.toggle_sidebar" => this.toggle_panel(Panel::Sidebar, window, cx),
                    "view.toggle_inspector" => this.toggle_panel(Panel::Inspector, window, cx),
                    _ => window.dispatch_action((spec.action)(), cx),
                });
            }),
            on_theme: Rc::new(move |pref, window, cx| {
                let _ = weak.update(cx, |this, cx| this.set_theme_pref(pref, window, cx));
            }),
        }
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

    /// A tree event from the sidebar: expanded flags live in `AppState::sidebar`, the selection
    /// in its `Selection` entity.
    pub(crate) fn handle_tree_event(&mut self, event: &TreeEvent, cx: &mut Context<Self>) {
        self.app.update(cx, |app, cx| {
            let selection = app.selection.clone();
            if app.sidebar.apply(event, &selection, cx) {
                cx.notify();
            }
        });
    }

    /// `view.toggle_sidebar`, `view.toggle_inspector`, `view.toggle_timeline`: flip the panel's
    /// effective state. Hiding a panel that holds focus moves focus to the viewport.
    pub fn toggle_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        // A row's menu would be left over nothing; its focus goes back first, then moves on
        // with the panel.
        self.close_menu(window, cx);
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
        // The palette and an open menu keep focus until they close.
        if self.palette.is_some() || self.menu.is_some() {
            return;
        }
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
    #[allow(clippy::too_many_lines)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        app_state::watch_text_input_focus(&self.app, &mut self.text_input_watch, window, cx);
        let tokens = theme::colors(self.dark, self.material);
        let layout = self.layout(window, cx);
        let title = self.app.read(cx).document_name().to_owned();
        if self.last_window_title != title {
            window.set_window_title(&title);
            self.last_window_title.clone_from(&title);
        }
        self.sync_menus(&layout, cx);
        let text_input_focused = self.app.read(cx).text_input_focused;
        let weak = cx.weak_entity();
        let on_event: shell::ShellHandler = Rc::new(move |event, window, cx| {
            let _ = weak.update(cx, |this, cx| this.handle_shell_event(event, window, cx));
        });
        let (leading, trailing) = {
            let ctx = self.toolbar_context(&tokens, window, cx);
            (
                ctx.leading(window, cx).into_any_element(),
                ctx.trailing(cx).into_any_element(),
            )
        };
        let sidebar_tree = {
            let app = self.app.read(cx);
            let model = app.sidebar.project(app.selection.read(cx).state());
            let weak = cx.weak_entity();
            let menu_target = weak.clone();
            Tree::new(
                tokens,
                model,
                self.shell_focus.sidebar.clone(),
                move |event, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.handle_tree_event(&event, cx));
                },
            )
            .on_context_menu(move |key, position, from_keyboard, window, cx| {
                let _ = menu_target.update(cx, |this, cx| {
                    this.open_row_menu(&key, position, from_keyboard, window, cx);
                });
            })
        };
        let sidebar_keys = sidebar_tree.key_handler();
        // The inspector shows the primary selected row's settings; `set_model` is cheap when
        // nothing changed, and it carries the theme to the fields.
        let primary = self
            .app
            .read(cx)
            .selection
            .read(cx)
            .state()
            .primary()
            .map(|k| k.row_key().clone());
        let mut inspector_model = self.inspector_state.model_for(primary.as_ref());
        // The reason a failed feature didn't build, as the tree row has it.
        inspector_model.problem = primary.as_ref().and_then(|key| {
            let row = self.app.read(cx).sidebar.row(key)?;
            row.state.error_message().map(str::to_owned)
        });
        self.inspector
            .update(cx, |p, cx| p.set_model(inspector_model, tokens, window, cx));
        let timeline = Timeline::new(tokens, self.timeline.clone());
        let palette = self.palette.as_ref().map(|p| p.view.clone());
        let shown_toasts = self.app.read(cx).toasts().shown();
        let viewport_focus = self.viewport.read(cx).focus_handle(cx);
        self.toasts.update(cx, |t, cx| {
            t.set_restore_focus(viewport_focus);
            t.set_toasts(shown_toasts, tokens, cx);
        });
        // The toasts sit at the bottom-centre of the viewport area, above the native view.
        let (vx, vy, vw, vh) = layout.viewport_rect();
        div()
            .id("workspace")
            .relative()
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
            .on_action(cx.listener(|this, _: &ZoomToFit, _, cx| {
                this.viewport.update(cx, |v, _| v.zoom_to_fit());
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
                .toolbar(leading)
                .toolbar_trailing(trailing)
                .viewport(self.viewport.clone())
                .sidebar_keys(sidebar_keys)
                .sidebar(sidebar_tree)
                .inspector(self.inspector.clone())
                .timeline(timeline),
            )
            // The overlay itself has no handlers and no background, so it never hears the pointer:
            // only the cards (which occlude) do, and a press anywhere else reaches the viewport.
            .child(
                div()
                    .absolute()
                    .left(px(vx))
                    .top(px(vy))
                    .w(px(vw))
                    .h(px(vh))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .items_center()
                    .pb(px(toast::BOTTOM_MARGIN))
                    .child(self.toasts.clone()),
            )
            .children(self.menu.as_ref().map(|m| m.view.clone()))
            .children(palette)
    }
}
