//! The Settings window (task 2.34; design-system.md section 10.12).
//!
//! A second, fixed-size window that ⌘, (or App > Settings…) opens. It is created lazily, the first
//! time it is asked for; asking again brings the existing one forward, never a second. It is
//! not a document window: closing it never quits the app ([`crate::workspace::is_document_window`]),
//! and ⌘W closes it through `performClose:` like any window.
//!
//! The page itself is `cad_ui::settings::SettingsView`. This module is the glue:
//! - **Choosing a theme** dispatches the same `app.theme_*` command the menu and the palette use,
//!   so the main window applies it, saves it through the settings model and moves the menu's check
//!   mark. The page shows the pick at once.
//! - **Following the theme.** The main window pushes its resolved look here whenever it applies a
//!   theme ([`theme_changed`]), so a theme chosen elsewhere (menu, palette, System following the
//!   Mac) moves this page too, and `System` is resolved once, by the window that owns the theme.
//!
//! - **The native title bar** is `AppKit`'s, drawn in the window's own appearance, so it is set to
//!   match the preference (System hands it back to the Mac).
//!
//! Always opaque, with no window blur: it has no sidebar to show through.

use cad_ui::settings::{SettingsEvent, SettingsView, ThemeChoice, WINDOW_HEIGHT, WINDOW_WIDTH};
use cad_ui::theme;
use cad_ui::tokens::Material;
use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, Entity, Global, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, Subscription, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions, div, px, size,
};

use crate::settings::ThemePref;
use crate::workspace::theme_command;

/// The window title (and what the native menu calls it).
pub const TITLE: &str = "Settings";

/// The theme preference a page choice stands for.
#[must_use]
pub fn pref_of(choice: ThemeChoice) -> ThemePref {
    match choice {
        ThemeChoice::System => ThemePref::System,
        ThemeChoice::Light => ThemePref::Light,
        ThemeChoice::Dark => ThemePref::Dark,
    }
}

/// The page choice a theme preference is shown as.
#[must_use]
pub fn choice_of(pref: ThemePref) -> ThemeChoice {
    match pref {
        ThemePref::System => ThemeChoice::System,
        ThemePref::Light => ThemeChoice::Light,
        ThemePref::Dark => ThemeChoice::Dark,
    }
}

/// The Settings window's root: the page, and the subscription that turns its events into
/// commands.
pub struct SettingsHost {
    page: Entity<SettingsView>,
    _subscription: Subscription,
}

impl SettingsHost {
    /// The page (tests and SELFTEST read what it shows).
    #[must_use]
    pub fn page(&self) -> &Entity<SettingsView> {
        &self.page
    }
}

impl Render for SettingsHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.page.clone())
    }
}

/// The open Settings window, if any (a stale handle after it closes is harmless: it is checked
/// against the live windows), and whether one is being opened (GPUI creates windows on its next
/// turn, and a second request in between must not create another).
#[derive(Default)]
struct SettingsWindow {
    handle: Option<WindowHandle<SettingsHost>>,
    opening: bool,
}

impl Global for SettingsWindow {}

/// The Settings window, if it is open.
#[must_use]
pub fn handle(cx: &App) -> Option<WindowHandle<SettingsHost>> {
    let open = cx.try_global::<SettingsWindow>().and_then(|g| g.handle)?;
    let any: gpui::AnyWindowHandle = open.into();
    cx.windows().contains(&any).then_some(open)
}

/// The Settings window's options: titled "Settings", opaque, and a fixed size like System
/// Settings' panes (so no Zoom and no Minimize).
fn window_options(display_id: Option<DisplayId>, bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..WindowOptions::default()
    }
}

/// Opens the Settings window, or brings it to the front when it is already open. Never creates a
/// second one. Call outside any window update (a deferred callback), like other window work.
pub fn open_or_focus(cx: &mut App) {
    if let Some(open) = handle(cx) {
        let focused = open.update(cx, |host, window, cx| {
            window.activate_window();
            if window.focused(cx).is_none() {
                host.page.read(cx).page_focus().focus(window, cx);
            }
        });
        if focused.is_ok() {
            cx.activate(true);
            return;
        }
    }
    if cx.default_global::<SettingsWindow>().opening {
        return;
    }
    cx.default_global::<SettingsWindow>().opening = true;
    // On the display the main window is on.
    let display = crate::workspace::main_display(cx);
    let bounds = Bounds::centered(display, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
    let opened = cx.open_window(window_options(display, bounds), move |window, cx| {
        // Read when the window is built (on GPUI's next turn), so a theme change in between
        // is not missed.
        let (pref, dark) = crate::workspace::current_look(cx);
        let colors = theme::colors(dark, Material::Opaque);
        let page = cx.new(|cx| SettingsView::new(colors, choice_of(pref), cx));
        page.read(cx).page_focus().focus(window, cx);
        let subscription = cx.subscribe(&page, |_, event: &SettingsEvent, cx| match event {
            SettingsEvent::Theme(choice) => choose_theme(pref_of(*choice), cx),
        });
        cx.new(|_| SettingsHost {
            page,
            _subscription: subscription,
        })
    });
    cx.spawn(async move |cx| {
        let result = opened.await;
        cx.update(|cx| {
            let global = cx.default_global::<SettingsWindow>();
            global.opening = false;
            match result {
                Ok(handle) => {
                    global.handle = Some(handle);
                    // Sets the title bar, and catches a theme change made while it was opening.
                    let (pref, dark) = crate::workspace::current_look(cx);
                    theme_changed(pref, dark, cx);
                    cx.activate(true);
                }
                Err(e) => eprintln!("the Settings window could not be opened: {e}"),
            }
        });
    })
    .detach();
}

/// Runs the theme command for `pref`, as the menu does. Deferred so the dispatch happens after
/// the page's own event handling.
fn choose_theme(pref: ThemePref, cx: &mut App) {
    let Some(spec) = crate::commands::get(theme_command(pref)) else {
        return;
    };
    let make = spec.action;
    cx.defer(move |cx| cx.dispatch_action(make().as_ref()));
}

/// The main window applied a theme: show it on the Settings page (when it is open). Deferred, so
/// it never updates the page while the page's window is itself being updated (a pick made there
/// reaches the main window through a command, which lands here).
pub fn theme_changed(pref: ThemePref, dark: bool, cx: &mut App) {
    let Some(open) = handle(cx) else {
        return;
    };
    let colors = theme::colors(dark, Material::Opaque);
    cx.defer(move |cx| {
        let _ = open.update(cx, |host, _, cx| {
            host.page
                .update(cx, |page, cx| page.set_look(choice_of(pref), colors, cx));
        });
    });
    let native = match pref {
        ThemePref::System => None,
        ThemePref::Light => Some(false),
        ThemePref::Dark => Some(true),
    };
    cx.spawn(async move |_| crate::native::set_window_appearance(TITLE, native))
        .detach();
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::semicolon_if_nothing_returned,
    clippy::assert_is_empty
)]
mod tests {
    use super::*;
    use crate::commands::native_items::{CloseWindow, WindowOps};
    use crate::commands::registry::{
        About, CommandPalette, FocusNextRegion, Settings, ThemeDark, ToggleSidebar, ZoomToFit,
    };
    use crate::settings::app::SettingsModel;
    use crate::settings::store::{DEBOUNCE, FILE_NAME};
    use crate::workspace::Workspace;
    use cad_ui::toolbar::HitRects;
    use cad_ui::widgets;
    use gpui::{
        Action, AnyWindowHandle, Modifiers, Pixels, Point, TestAppContext, VisualTestContext,
        WindowAppearance,
    };
    use std::cell::Cell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    /// A scratch settings folder, removed on drop. Tests never use the real settings folder.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "cadapp-settings-window-test-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn file_theme(&self) -> Option<String> {
            let bytes = std::fs::read(self.0.join(FILE_NAME)).ok()?;
            let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
            v.get("theme")?.as_str().map(str::to_owned)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Rig {
        scratch: Scratch,
        main: gpui::WindowHandle<cad_ui::Root>,
        model: Entity<SettingsModel>,
        rects: HitRects,
        closes: Rc<Cell<u32>>,
        quits: Rc<Cell<u32>>,
    }

    /// The app as `main` builds it: settings in a scratch folder, the command registry with its
    /// real sink, the native items (⌘W records instead of calling `AppKit`), the quit rule
    /// (recording instead of quitting), and the main window.
    fn rig(cx: &mut TestAppContext, name: &str) -> Rig {
        let scratch = Scratch::new(name);
        let closes = Rc::new(Cell::new(0));
        let quits = Rc::new(Cell::new(0));
        let dir = scratch.path().to_owned();
        let (model, rects) = cx.update(|cx| {
            widgets::init(cx);
            let model = crate::settings::app::install(&dir, cx);
            crate::commands::install(cx, &crate::workspace::app_command_sink());
            let counter = Rc::clone(&closes);
            crate::commands::install_native_items(
                cx,
                &WindowOps {
                    close: Rc::new(move || counter.set(counter.get() + 1)),
                    minimize: Rc::new(|| {}),
                    zoom: Rc::new(|| {}),
                },
            );
            let counter = Rc::clone(&quits);
            crate::workspace::install_quit_rule(cx, move |_| counter.set(counter.get() + 1));
            (model, HitRects::install(cx))
        });
        let main = cx.add_window(|window, cx| {
            let workspace = cx.new(|cx| Workspace::new(window, cx));
            cad_ui::Root::new(workspace, window, cx)
        });
        cx.run_until_parked();
        Rig {
            scratch,
            main,
            model,
            rects,
            closes,
            quits,
        }
    }

    fn settings_windows(cx: &mut TestAppContext) -> Vec<AnyWindowHandle> {
        cx.windows()
            .into_iter()
            .filter(|w| w.downcast::<SettingsHost>().is_some())
            .collect()
    }

    fn open_handle(cx: &mut TestAppContext) -> gpui::WindowHandle<SettingsHost> {
        cx.update(|cx| handle(cx))
            .expect("the Settings window is open")
    }

    fn workspace(rig: &Rig, cx: &mut TestAppContext) -> Entity<Workspace> {
        cx.update(|cx| {
            rig.main
                .read(cx)
                .map(|root| root.view().clone().downcast::<Workspace>().unwrap())
                .unwrap()
        })
    }

    /// The main window's preference and whether it is dark.
    fn main_look(rig: &Rig, cx: &mut TestAppContext) -> (ThemePref, bool) {
        let ws = workspace(rig, cx);
        ws.read_with(cx, |w, _| (w.theme_pref(), w.is_dark()))
    }

    /// What the Settings page shows: the choice, and whether its colours are the dark ones.
    fn page_look(cx: &mut TestAppContext) -> (ThemeChoice, bool) {
        let handle = open_handle(cx);
        cx.update(|cx| {
            handle
                .update(cx, |host, _, cx| {
                    let page = host.page().read(cx);
                    (
                        page.theme(),
                        *page.colors() == theme::colors(true, Material::Opaque),
                    )
                })
                .unwrap()
        })
    }

    fn centre(rig: &Rig, id: &str) -> Point<Pixels> {
        rig.rects
            .all()
            .iter()
            .find(|(k, _)| k == id)
            .unwrap_or_else(|| panic!("no rect for {id}"))
            .1
            .center()
    }

    fn press_settings(rig: &Rig, cx: &mut TestAppContext) {
        let main: AnyWindowHandle = rig.main.into();
        cx.simulate_keystrokes(main, "cmd-,");
        cx.run_until_parked();
    }

    /// Click segment `index` of the Theme control in the open Settings window.
    fn click_theme(rig: &Rig, cx: &mut TestAppContext, index: usize) {
        let handle: AnyWindowHandle = open_handle(cx).into();
        let at = centre(rig, &format!("settings-theme-{index}"));
        let mut vcx = VisualTestContext::from_window(handle, cx);
        vcx.simulate_click(at, Modifiers::none());
        vcx.run_until_parked();
    }

    /// ⌘, opens the window once; a second ⌘, (from either window) focuses it and never opens
    /// another.
    #[gpui::test]
    fn cmd_comma_opens_one_window_and_focuses_it_again(cx: &mut TestAppContext) {
        let rig = rig(cx, "open");
        assert!(settings_windows(cx).is_empty(), "created lazily");
        press_settings(&rig, cx);
        assert_eq!(settings_windows(cx).len(), 1);
        let first = open_handle(cx);
        // (The headless platform doesn't make a new window key; SELFTEST checks that for real.)
        // From the main window again, with the main window active.
        cx.update(|cx| {
            rig.main
                .update(cx, |_, window, _| window.activate_window())
                .unwrap();
        });
        assert_eq!(cx.update(|cx| cx.active_window()), Some(rig.main.into()));
        press_settings(&rig, cx);
        assert_eq!(settings_windows(cx).len(), 1, "never a second window");
        assert_eq!(open_handle(cx), first, "the same window");
        assert_eq!(
            cx.update(|cx| cx.active_window()),
            Some(first.into()),
            "it came forward"
        );
        // From the Settings window itself (a global shortcut).
        cx.simulate_keystrokes(first.into(), "cmd-,");
        cx.run_until_parked();
        assert_eq!(settings_windows(cx).len(), 1);
        // Closed, then two requests in a row: one new window.
        cx.update(|cx| {
            first
                .update(cx, |_, window, _| window.remove_window())
                .unwrap();
        });
        cx.run_until_parked();
        assert_eq!(settings_windows(cx).len(), 0);
        cx.update(|cx| {
            open_or_focus(cx);
            open_or_focus(cx);
        });
        cx.run_until_parked();
        assert_eq!(settings_windows(cx).len(), 1, "one window for two requests");
    }

    /// The window has the Settings title, the page's fixed size, and the Theme choices.
    #[gpui::test]
    fn the_window_is_a_fixed_size_titled_settings_page(cx: &mut TestAppContext) {
        let rig = rig(cx, "shape");
        press_settings(&rig, cx);
        let handle = open_handle(cx);
        let size = cx.update(|cx| {
            handle
                .update(cx, |_, window, _| window.viewport_size())
                .unwrap()
        });
        // The test platform doesn't report the title the window was opened with, so check the
        // options the window is opened with.
        let options = window_options(
            None,
            Bounds::new(
                gpui::point(px(0.), px(0.)),
                gpui::size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)),
            ),
        );
        let titlebar = options.titlebar.expect("a titled window");
        assert_eq!(titlebar.title.as_ref().map(AsRef::as_ref), Some(TITLE));
        assert!(!options.is_resizable && !options.is_minimizable);
        assert!((f32::from(size.width) - WINDOW_WIDTH).abs() < 0.5);
        assert!((f32::from(size.height) - WINDOW_HEIGHT).abs() < 0.5);
        // It starts on the saved/default preference.
        assert_eq!(page_look(cx), (ThemeChoice::System, false));
    }

    /// Choosing Dark in Settings applies at once to the main window and the Settings page, and is
    /// written through the settings store (in memory at once, on disk after the debounce).
    #[gpui::test]
    fn choosing_dark_applies_to_both_windows_and_persists(cx: &mut TestAppContext) {
        let rig = rig(cx, "dark");
        press_settings(&rig, cx);
        assert_eq!(main_look(&rig, cx), (ThemePref::System, false));
        click_theme(&rig, cx, 2);
        assert_eq!(main_look(&rig, cx), (ThemePref::Dark, true), "main window");
        assert_eq!(page_look(cx), (ThemeChoice::Dark, true), "Settings page");
        assert_eq!(
            rig.model.read_with(cx, |m, _| m.settings().theme),
            ThemePref::Dark,
            "written through the settings store"
        );
        assert_eq!(rig.scratch.file_theme(), None, "the write is debounced");
        cx.executor().advance_clock(DEBOUNCE * 2);
        cx.run_until_parked();
        assert_eq!(rig.scratch.file_theme().as_deref(), Some("dark"));
        // The command that ran is the menu's own.
        let log = cx.update(|cx| *cx.global::<crate::workspace::AppCommandLog>());
        assert_eq!(
            log.last.map(crate::commands::CommandId::as_str),
            Some("app.theme_dark")
        );
        // And back to Light.
        click_theme(&rig, cx, 1);
        assert_eq!(main_look(&rig, cx), (ThemePref::Light, false));
        assert_eq!(page_look(cx), (ThemeChoice::Light, false));
    }

    /// A theme chosen elsewhere (here the menu's command) moves the open page too.
    #[gpui::test]
    fn a_theme_chosen_elsewhere_moves_the_page(cx: &mut TestAppContext) {
        let rig = rig(cx, "elsewhere");
        press_settings(&rig, cx);
        cx.update(|cx| cx.dispatch_action(&ThemeDark));
        cx.run_until_parked();
        assert_eq!(main_look(&rig, cx), (ThemePref::Dark, true));
        assert_eq!(page_look(cx), (ThemeChoice::Dark, true));
    }

    /// With System chosen, both windows follow an appearance change; an explicit choice ignores it.
    #[gpui::test]
    fn system_follows_an_appearance_change(cx: &mut TestAppContext) {
        let rig = rig(cx, "system");
        press_settings(&rig, cx);
        let ws = workspace(&rig, cx);
        let simulate = |cx: &mut TestAppContext, dark: bool| {
            let appearance = if dark {
                WindowAppearance::Dark
            } else {
                WindowAppearance::Light
            };
            cx.update(|cx| {
                rig.main
                    .update(cx, |_, window, cx| {
                        ws.update(cx, |w, cx| w.simulate_appearance(appearance, window, cx));
                    })
                    .unwrap();
            });
            cx.run_until_parked();
        };
        assert_eq!(page_look(cx), (ThemeChoice::System, false));
        for dark in [true, false, true] {
            simulate(cx, dark);
            assert_eq!(
                main_look(&rig, cx),
                (ThemePref::System, dark),
                "main {dark}"
            );
            assert_eq!(page_look(cx), (ThemeChoice::System, dark), "page {dark}");
        }
        // Light chosen: the Mac going dark changes nothing.
        click_theme(&rig, cx, 1);
        simulate(cx, true);
        assert_eq!(main_look(&rig, cx), (ThemePref::Light, false));
        assert_eq!(page_look(cx), (ThemeChoice::Light, false));
    }

    /// Settings opened while Dark is already chosen shows Dark, and one saved as Dark comes back
    /// Dark (a relaunch on the same folder).
    #[gpui::test]
    fn a_saved_theme_comes_back_and_the_page_opens_on_it(cx: &mut TestAppContext) {
        let rig = rig(cx, "relaunch");
        press_settings(&rig, cx);
        click_theme(&rig, cx, 2);
        cx.executor().advance_clock(DEBOUNCE * 2);
        cx.run_until_parked();
        assert_eq!(rig.scratch.file_theme().as_deref(), Some("dark"));
        // Load what was written, as a new process would.
        let loaded = crate::settings::store::SettingsStore::load(rig.scratch.path());
        assert_eq!(loaded.store.settings().theme, ThemePref::Dark);
        // Close and reopen: the new page starts on Dark.
        let first = open_handle(cx);
        cx.update(|cx| {
            first
                .update(cx, |_, window, _| window.remove_window())
                .unwrap()
        });
        cx.run_until_parked();
        press_settings(&rig, cx);
        assert_eq!(page_look(cx), (ThemeChoice::Dark, true));
    }

    /// Closing Settings doesn't quit; closing the main (document) window does.
    #[gpui::test]
    fn closing_settings_does_not_quit_but_closing_the_main_window_does(cx: &mut TestAppContext) {
        let rig = rig(cx, "quit");
        press_settings(&rig, cx);
        let settings = open_handle(cx);
        cx.update(|cx| {
            assert!(!crate::workspace::is_document_window(
                cx,
                AnyWindowHandle::from(settings).window_id()
            ));
            assert!(crate::workspace::is_document_window(
                cx,
                AnyWindowHandle::from(rig.main).window_id()
            ));
            settings
                .update(cx, |_, window, _| window.remove_window())
                .unwrap();
        });
        cx.run_until_parked();
        assert!(settings_windows(cx).is_empty());
        assert_eq!(rig.quits.get(), 0, "closing Settings must not quit");
        assert!(
            cx.windows().contains(&rig.main.into()),
            "the main window stays"
        );
        cx.update(|cx| {
            rig.main
                .update(cx, |_, window, _| window.remove_window())
                .unwrap()
        });
        cx.run_until_parked();
        assert_eq!(rig.quits.get(), 1, "closing the main window quits");
    }

    /// ⌘W in Settings reaches the native close operation (`performClose:` in the app), once.
    #[gpui::test]
    fn cmd_w_in_settings_runs_the_native_close(cx: &mut TestAppContext) {
        let rig = rig(cx, "cmdw");
        press_settings(&rig, cx);
        let settings = open_handle(cx);
        assert_eq!(rig.closes.get(), 0);
        cx.simulate_keystrokes(settings.into(), "cmd-w");
        cx.run_until_parked();
        assert_eq!(rig.closes.get(), 1);
    }

    /// Menu validation (GPUI asks whether an action is available in the key window): with Settings
    /// key, `app.*` and the native items are available, and the main window's View and Window
    /// commands and every Edit command are not; with the main window key they are.
    #[gpui::test]
    fn menu_items_follow_the_key_window(cx: &mut TestAppContext) {
        let rig = rig(cx, "menus");
        press_settings(&rig, cx);
        let available =
            |cx: &mut TestAppContext, a: &dyn Action| cx.update(|cx| cx.is_action_available(a));
        // Settings is key.
        for (name, ok) in [
            ("app.settings", available(cx, &Settings)),
            ("app.about", available(cx, &About)),
            ("app.command_palette", available(cx, &CommandPalette)),
            ("app.theme_dark", available(cx, &ThemeDark)),
            ("native close", available(cx, &CloseWindow)),
        ] {
            assert!(ok, "{name} must be available with Settings key");
        }
        for (name, ok) in [
            ("view.zoom_to_fit", available(cx, &ZoomToFit)),
            ("view.toggle_sidebar", available(cx, &ToggleSidebar)),
            ("window.focus_next_region", available(cx, &FocusNextRegion)),
            ("edit.undo", available(cx, &widgets::Undo)),
            ("edit.redo", available(cx, &widgets::Redo)),
            ("edit.cut", available(cx, &widgets::Cut)),
            ("edit.copy", available(cx, &widgets::Copy)),
            ("edit.paste", available(cx, &widgets::Paste)),
            ("edit.select_all", available(cx, &widgets::SelectAll)),
        ] {
            assert!(!ok, "{name} must be greyed with Settings key");
        }
        // The main window key.
        cx.update(|cx| rig.main.update(cx, |_, w, _| w.activate_window()).unwrap());
        assert!(available(cx, &ZoomToFit) && available(cx, &ToggleSidebar));
        assert!(available(cx, &FocusNextRegion));
        assert!(available(cx, &Settings));
    }

    /// Resizing or moving the main window saves its frame to the settings, for the next launch.
    #[gpui::test]
    fn the_main_window_frame_is_saved(cx: &mut TestAppContext) {
        let rig = rig(cx, "frame");
        assert_eq!(
            rig.model
                .read_with(cx, |m, _| m.settings().window_frame.clone()),
            None
        );
        let vcx = VisualTestContext::from_window(rig.main.into(), cx);
        vcx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
        vcx.run_until_parked();
        assert_eq!(
            rig.model
                .read_with(cx, |m, _| m.settings().window_frame.clone()),
            None,
            "not while the window may still be moving"
        );
        cx.executor().advance_clock(crate::window_frame::SETTLE * 2);
        cx.run_until_parked();
        let frame = rig
            .model
            .read_with(cx, |m, _| m.settings().window_frame.clone())
            .expect("the frame is remembered");
        assert!((frame.width() - 1200.0).abs() < 0.5 && (frame.height() - 800.0).abs() < 0.5);
        cx.executor().advance_clock(DEBOUNCE * 2);
        cx.run_until_parked();
        let loaded = crate::settings::store::SettingsStore::load(rig.scratch.path());
        assert_eq!(loaded.store.settings().window_frame, Some(frame));
    }
}
