//! SELFTEST of the Settings window (task 2.34), driven with real `NSEvent`s and the native menu
//! bar: it opens from the App menu and from a real ⌘, (never a second window), has the fixed
//! size and no resize or minimize, shows the menu bar's key-window rules (app and native items
//! enabled; View, Window and Edit items greyed), applies a theme at once to both windows and
//! saves it, follows an appearance change under System, closes with a real ⌘W without quitting,
//! and the app comes back in the saved theme on a relaunch.
//!
//! The relaunch runs a child copy of this executable on a copy of the settings folder. It
//! never touches the user's settings: the parent's own folder is a per-process temporary one
//! under SELFTEST, and the child gets a private copy.

use super::menus::{
    cmd_key, command_log, expect_enabled, find, global_item, items, key_window_number, perform,
    plain_key, rekey, submenu, top,
};
use super::{LEFT_DOWN, LEFT_UP, MOUSE_MOVED, Ns, mouse, sleep};
use crate::commands::menu;
use crate::commands::{Category, get};
use crate::settings::store;
use crate::settings_window::{self, choice_of};
use crate::workspace::{ThemePref, Workspace, theme_command};
use cad_ui::settings::{ThemeChoice, WINDOW_HEIGHT, WINDOW_WIDTH};
use cad_ui::theme;
use cad_ui::tokens::Material;
use cad_ui::toolbar::HitRects;
use gpui::{AsyncWindowContext, Context, WeakEntity, Window};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSString;
use std::time::Duration;

/// The Theme control's segments, by index (the order of `ThemeChoice::ALL`). Where each one is
/// comes from the page's own hit rects (see [`segment_centre`]), not from constants.
const SYSTEM: usize = 0;
const LIGHT: usize = 1;
const DARK: usize = 2;

const KEYCODE_COMMA: u16 = 43;
const KEYCODE_W: u16 = 13;
const KEYCODE_LEFT: u16 = 123;
const KEYCODE_HOME: u16 = 115;
const KEY_LEFT: &str = "\u{f702}";
const KEY_HOME: &str = "\u{f729}";

/// `NSWindowStyleMaskMiniaturizable` and `NSWindowStyleMaskResizable`.
const STYLE_MINIATURIZABLE: usize = 1 << 2;
const STYLE_RESIZABLE: usize = 1 << 3;

/// The relaunch child's marker (see `main`'s environment contract).
pub fn relaunch_requested() -> bool {
    std::env::var("SELFTEST_RELAUNCH").as_deref() == Ok("1")
}

/// Whether the environment is safe for the relaunch child: it must have an absolute config
/// folder, so it can never read or rewrite the real settings. True when it is not a child.
pub fn relaunch_config_ok() -> bool {
    !relaunch_requested()
        || std::env::var_os(store::CONFIG_DIR_ENV)
            .is_some_and(|d| std::path::Path::new(&d).is_absolute())
}

/// The relaunch child: wait for the first frames, print the theme the app came up in, and exit.
pub fn relaunch_report(
    ws: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor()
            .timer(Duration::from_millis(900))
            .await;
        let frame = cx.update(|window, _| window.bounds()).unwrap_or_default();
        let line = ws.read_with(cx, |w, cx| {
            format!(
                "RELAUNCH_THEME pref={:?} dark={} viewport_dark={} frame={:.1},{:.1},{:.1}x{:.1}",
                w.theme_pref(),
                w.is_dark(),
                w.viewport.read(cx).is_dark(),
                f32::from(frame.origin.x),
                f32::from(frame.origin.y),
                f32::from(frame.size.width),
                f32::from(frame.size.height),
            )
        });
        match line {
            Ok(line) => println!("{line}"),
            Err(e) => println!("RELAUNCH_FAIL {e}"),
        }
        std::process::exit(0);
    })
    .detach();
}

fn nswindows() -> Vec<Retained<AnyObject>> {
    // SAFETY: AppKit getters on the main thread (GPUI's foreground executor runs on it).
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let windows: *mut AnyObject = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        (0..count)
            .filter_map(|i| {
                let w: *mut AnyObject = msg_send![windows, objectAtIndex: i];
                Retained::retain(w)
            })
            .collect()
    }
}

/// The visible windows titled `title`.
fn windows_titled(title: &str) -> Vec<Ns> {
    nswindows()
        .into_iter()
        .filter_map(|w| {
            // SAFETY: AppKit getters on a live window on the main thread.
            unsafe {
                let visible: bool = msg_send![&*w, isVisible];
                let t: Option<Retained<NSString>> = msg_send![&*w, title];
                if !visible || t?.to_string() != title {
                    return None;
                }
                let content: *mut AnyObject = msg_send![&*w, contentView];
                if content.is_null() {
                    return None;
                }
                let number: isize = msg_send![&*w, windowNumber];
                Some(Ns { window: w, number })
            }
        })
        .collect()
}

/// Waits up to 3 s for exactly `want` Settings windows; returns the first one.
async fn wait_settings(cx: &mut AsyncWindowContext, want: usize) -> Result<Option<Ns>, String> {
    let mut last = 0;
    for _ in 0..60 {
        let found = windows_titled(settings_window::TITLE);
        last = found.len();
        if last == want {
            // Let a window that is still opening settle (a second one would show up now).
            sleep(cx, 120).await;
            let again = windows_titled(settings_window::TITLE);
            if again.len() == want {
                return Ok(again.into_iter().next());
            }
            last = again.len();
        }
        sleep(cx, 50).await;
    }
    Err(format!("{last} Settings windows, want {want}"))
}

fn content_size(ns: &Ns) -> (f64, f64) {
    // SAFETY: AppKit getters on a live window on the main thread.
    let frame: CGRect = unsafe {
        let content: *mut AnyObject = msg_send![&*ns.window, contentView];
        msg_send![content, frame]
    };
    (frame.size.width, frame.size.height)
}

fn style_mask(ns: &Ns) -> usize {
    // SAFETY: AppKit getter on a live window.
    unsafe { msg_send![&*ns.window, styleMask] }
}

fn is_key_number(ns: &Ns) -> bool {
    key_window_number() == Some(ns.number)
}

/// A real click at `x` on the Theme row. GPUI finds the hovered element from the last mouse
/// move, one frame later, so the pointer moves first and rests a moment.
async fn click(ns: &Ns, cx: &mut AsyncWindowContext, segment: usize) -> Result<(), String> {
    let (x, y) = segment_centre(cx, segment)?;
    mouse(ns, MOUSE_MOVED, x, y);
    sleep(cx, 120).await;
    mouse(ns, LEFT_DOWN, x, y);
    sleep(cx, 40).await;
    mouse(ns, LEFT_UP, x, y);
    Ok(())
}

/// The centre of the Theme control's segment `index` in window points, from the rectangle the
/// page recorded when it painted (SELFTEST installs the recorder at the start).
fn segment_centre(cx: &mut AsyncWindowContext, index: usize) -> Result<(f32, f32), String> {
    let id = format!("settings-theme-{index}");
    cx.update(|_, cx| {
        let rects = cx
            .try_global::<HitRects>()
            .ok_or("the hit-rect recorder is not installed")?;
        let (_, b) = rects
            .all()
            .into_iter()
            .find(|(k, _)| *k == id)
            .ok_or_else(|| format!("the page recorded no rect for {id}"))?;
        let c = b.center();
        Ok((f32::from(c.x), f32::from(c.y)))
    })
    .map_err(|e| e.to_string())?
}

fn key_with_text(ns: &Ns, text: &str, code: u16) {
    plain_key(ns, text, code);
}

/// What the app shows, read from the main window and the Settings page.
#[derive(Debug, PartialEq)]
struct Look {
    pref: ThemePref,
    main_dark: bool,
    page: Option<(ThemeChoice, bool)>,
    /// Whether the Settings window's native title bar is dark.
    title_bar_dark: Option<bool>,
}

fn look(ws: &WeakEntity<Workspace>, cx: &mut AsyncWindowContext) -> Result<Look, String> {
    let (pref, main_dark) = ws
        .read_with(cx, |w, _| (w.theme_pref(), w.is_dark()))
        .map_err(|e| e.to_string())?;
    let page = cx
        .update(|_, cx| {
            let handle = settings_window::handle(cx)?;
            handle
                .update(cx, |host, _, cx| {
                    let page = host.page().read(cx);
                    let dark = *page.colors() == theme::colors(true, Material::Opaque);
                    (page.theme(), dark)
                })
                .ok()
        })
        .map_err(|e| e.to_string())?;
    Ok(Look {
        pref,
        main_dark,
        page,
        title_bar_dark: crate::native::window_is_dark(settings_window::TITLE),
    })
}

/// Waits up to 2 s until the main window and the page agree on `pref` and `dark`.
async fn wait_look(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    pref: ThemePref,
    dark: bool,
    what: &str,
) -> Result<(), String> {
    let want = Look {
        pref,
        main_dark: dark,
        page: Some((choice_of(pref), dark)),
        title_bar_dark: Some(dark),
    };
    let mut got = look(ws, cx)?;
    for _ in 0..80 {
        if got == want {
            println!(
                "selftest: {what}: main window, Settings page and title bar show {pref:?}, dark={dark}"
            );
            return Ok(());
        }
        sleep(cx, 25).await;
        got = look(ws, cx)?;
    }
    Err(format!("{what}: showing {got:?}, want {want:?}"))
}

fn saved_theme() -> Option<String> {
    let bytes = std::fs::read(store::config_dir().join(store::FILE_NAME)).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    v.get("theme")?.as_str().map(str::to_owned)
}

/// Waits up to 3 s (the write is debounced 500 ms) for the file to say `theme`.
async fn wait_saved(cx: &mut AsyncWindowContext, theme: &str) -> Result<(), String> {
    for _ in 0..60 {
        if saved_theme().as_deref() == Some(theme) {
            return Ok(());
        }
        sleep(cx, 50).await;
    }
    Err(format!(
        "settings.json says theme {:?}, want {theme:?}",
        saved_theme()
    ))
}

/// With the Settings window key: app and native items enabled, View, Window and Edit items
/// greyed, as the 2.31 review notes ask.
fn menu_rules() -> Result<(), String> {
    let why = "the Settings window is key";
    let app = top(Category::App)?;
    for title in [
        "About cadApp",
        "Settings…",
        "Hide cadApp",
        "Hide Others",
        "Show All",
        "Quit cadApp",
    ] {
        expect_enabled(&app, title, true, why)?;
    }
    expect_enabled(&*top(Category::File)?, "Close Window", true, why)?;
    // `Minimize` and `Zoom` are native items with global listeners, so they stay enabled in the
    // menu; the window itself has neither button (checked separately).
    let window = top(Category::Window)?;
    for title in ["Minimize", "Zoom"] {
        expect_enabled(&window, title, true, why)?;
    }
    for id in ["window.focus_next_region", "window.focus_prev_region"] {
        let spec = get(id).ok_or_else(|| format!("no command {id}"))?;
        expect_enabled(&window, &menu::menu_title(spec, None), false, why)?;
    }
    let view = top(Category::View)?;
    for (hide, show) in [
        ("Hide Sidebar", "Show Sidebar"),
        ("Hide Inspector", "Show Inspector"),
        ("Hide Timeline", "Show Timeline"),
    ] {
        let title = if find(&view, hide).is_ok() {
            hide
        } else {
            show
        };
        expect_enabled(&view, title, false, why)?;
    }
    expect_enabled(&view, "Zoom to Fit", false, why)?;
    expect_enabled(&view, "Command Palette", true, why)?;
    let appearance = submenu(&view, "Appearance")?;
    for i in items(&appearance) {
        expect_enabled(&appearance, &i.title().to_string(), true, why)?;
    }
    let edit = top(Category::Edit)?;
    for title in ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"] {
        expect_enabled(&edit, title, false, "the Settings window has no text field")?;
    }
    println!(
        "selftest: with the Settings window key: app and native items enabled; View, Window and Edit items greyed"
    );
    Ok(())
}

/// The whole Settings window check. Starts with the window just opened by App > Settings… and the
/// main window the one that opened it; ends with the window closed and the main window key.
pub async fn settings_check(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let start_pref = ws
        .read_with(cx, |w, _| w.theme_pref())
        .map_err(|e| e.to_string())?;
    let result = steps(main, ws, cx).await;
    // However the steps ended, leave no Settings window and the original theme behind.
    for ns in windows_titled(settings_window::TITLE) {
        // SAFETY: AppKit call on the main thread; the window is live.
        unsafe {
            let _: () = msg_send![&*ns.window, close];
        }
    }
    crate::native::set_app_appearance(None);
    let restored = ws.update_in(cx, |w, window, cx| w.set_theme_pref(start_pref, window, cx));
    sleep(cx, 200).await;
    let rekeyed = rekey(main, cx).await;
    result?;
    restored.map_err(|e| e.to_string())?;
    rekeyed
}

#[allow(clippy::too_many_lines)]
async fn steps(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    // 1. App > Settings… opened one window, fixed in size, with no resize or minimize.
    let settings = wait_settings(cx, 1)
        .await?
        .ok_or("App > Settings… opened no window")?;
    let (w, h) = content_size(&settings);
    let viewport = cx
        .update(|_, cx| {
            settings_window::handle(cx).and_then(|hd| {
                hd.update(cx, |_, window, _| {
                    let s = window.viewport_size();
                    (f32::from(s.width), f32::from(s.height))
                })
                .ok()
            })
        })
        .map_err(|e| e.to_string())?;
    println!("selftest: Settings content view {w}x{h}, GPUI viewport {viewport:?}");
    // AppKit makes the content 1 pt taller than asked (seen on macOS 27); the page
    // is anchored at the top, so the spare point is plain window colour at the bottom.
    if (w - f64::from(WINDOW_WIDTH)).abs() > 0.5 || (h - f64::from(WINDOW_HEIGHT)).abs() > 1.5 {
        return Err(format!(
            "the Settings window's content is {w}x{h}, want {WINDOW_WIDTH}x{WINDOW_HEIGHT}"
        ));
    }
    let mask = style_mask(&settings);
    if mask & STYLE_RESIZABLE != 0 || mask & STYLE_MINIATURIZABLE != 0 {
        return Err(format!(
            "the Settings window can be resized or minimized (style mask {mask:#x})"
        ));
    }
    rekey(&settings, cx).await?;
    println!(
        "selftest: App > Settings… opened one {w}x{h} window titled {:?}, not resizable or minimizable",
        settings_window::TITLE
    );

    // 2. Menu rules with Settings as the key window.
    menu_rules()?;

    // 3. A real ⌘, in the Settings window and in the main window never opens a second one, and
    // from the main window it brings Settings forward.
    cmd_key(&settings, ",", KEYCODE_COMMA);
    sleep(cx, 300).await;
    wait_settings(cx, 1).await?;
    rekey(main, cx).await?;
    if is_key_number(&settings) {
        return Err("the main window could not be made key".into());
    }
    let before = command_log(cx)?;
    cmd_key(main, ",", KEYCODE_COMMA);
    sleep(cx, 400).await;
    let one = wait_settings(cx, 1)
        .await?
        .ok_or("⌘, from the main window closed Settings")?;
    let after = command_log(cx)?;
    if one.number != settings.number
        || !is_key_number(&settings)
        || after.last.map(crate::commands::CommandId::as_str) != Some("app.settings")
        || after.runs != before.runs + 1
    {
        return Err(format!(
            "⌘, from the main window: the same Settings window key={}, log {after:?}",
            is_key_number(&settings)
        ));
    }
    println!(
        "selftest: ⌘, in either window kept one Settings window; from the main window it came forward and is key"
    );

    // 4. Start from Light so each pick below is a change.
    ws.update_in(cx, |w, window, cx| {
        w.set_theme_pref(ThemePref::Light, window, cx);
    })
    .map_err(|e| e.to_string())?;
    wait_look(ws, cx, ThemePref::Light, false, "start state").await?;

    // 5. A real click on Dark applies to the main window and the page at once, and is saved.
    let started = std::time::Instant::now();
    click(&settings, cx, DARK).await?;
    wait_look(ws, cx, ThemePref::Dark, true, "click Dark").await?;
    let applied_ms = started.elapsed().as_millis();
    wait_saved(cx, "dark").await?;
    println!(
        "selftest: clicking Dark in Settings applied to both windows in {applied_ms} ms and settings.json says dark"
    );

    // 6. The app comes back in Dark on a relaunch with the same settings.
    relaunch_check(main, ws, cx).await?;

    // 7. Keyboard: the arrows change the theme (Left from Dark is Light; Home is System).
    key_with_text(&settings, KEY_LEFT, KEYCODE_LEFT);
    wait_look(ws, cx, ThemePref::Light, false, "Left arrow").await?;
    click(&settings, cx, DARK).await?;
    wait_look(ws, cx, ThemePref::Dark, true, "click Dark again").await?;
    click(&settings, cx, LIGHT).await?;
    wait_look(ws, cx, ThemePref::Light, false, "click Light").await?;
    key_with_text(&settings, KEY_HOME, KEYCODE_HOME);
    // System resolves to whatever the Mac is set to right now.
    let system_dark = cx
        .update(|_, cx| theme::is_dark(cx.window_appearance()))
        .map_err(|e| e.to_string())?;
    wait_look(ws, cx, ThemePref::System, system_dark, "Home key (System)").await?;
    // The System segment is the one Home selected: a click there changes nothing.
    click(&settings, cx, SYSTEM).await?;
    sleep(cx, 150).await;
    wait_look(ws, cx, ThemePref::System, system_dark, "click System").await?;

    // 8. With System chosen, both windows follow an appearance change.
    for dark in [true, false, true, false] {
        crate::native::set_app_appearance(Some(dark));
        wait_look(
            ws,
            cx,
            ThemePref::System,
            dark,
            &format!("NSApp.appearance dark={dark}"),
        )
        .await?;
    }
    crate::native::set_app_appearance(None);
    wait_saved(cx, "system").await?;

    // 9. A theme chosen from the menu bar moves the page too.
    let dark_title = menu::menu_title(
        get(theme_command(ThemePref::Dark)).ok_or("no dark command")?,
        None,
    );
    perform(
        &*submenu(&*top(Category::View)?, "Appearance")?,
        &dark_title,
    )?;
    wait_look(ws, cx, ThemePref::Dark, true, "View > Appearance > Dark").await?;

    // 10. A real ⌘W closes the window (performClose:), without quitting.
    rekey(&settings, cx).await?;
    cmd_key(&settings, "w", KEYCODE_W);
    wait_settings(cx, 0).await?;
    rekey(main, cx).await?;
    if key_window_number() != Some(main.number) {
        return Err("closing Settings did not leave the main window key".into());
    }
    println!("selftest: real ⌘W closed the Settings window; the app is still running");

    // 11. It comes back through the menu bar (a fresh window), shows the current theme, and
    // File > Close Window closes it.
    global_item(cx, &*top(Category::App)?, "Settings…", "app.settings").await?;
    let again = wait_settings(cx, 1)
        .await?
        .ok_or("Settings did not reopen")?;
    wait_look(ws, cx, ThemePref::Dark, true, "reopened").await?;
    rekey(&again, cx).await?;
    perform(&*top(Category::File)?, "Close Window")?;
    wait_settings(cx, 0).await?;
    println!("selftest: Settings reopened showing Dark; File > Close Window closed it");
    Ok(())
}

/// A scratch folder that is removed when it goes out of scope, however the check ends.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The main window's frame (origin and size, in GPUI's coordinates) as `[x, y, w, h]`.
fn main_frame(ws: &WeakEntity<Workspace>, cx: &mut AsyncWindowContext) -> Result<[f32; 4], String> {
    let b = ws
        .update_in(cx, |_, window, _| window.bounds())
        .map_err(|e| e.to_string())?;
    Ok([
        f32::from(b.origin.x),
        f32::from(b.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height),
    ])
}

/// `frame=x,y,WxH` from the child's report line.
fn parse_frame(line: &str) -> Option<[f32; 4]> {
    let value = line.split("frame=").nth(1)?.split_whitespace().next()?;
    let mut parts = value.split(',');
    let left = parts.next()?.parse().ok()?;
    let top = parts.next()?.parse().ok()?;
    let (width, height) = parts.next()?.split_once('x')?;
    parts
        .next()
        .is_none()
        .then_some([left, top, width.parse().ok()?, height.parse().ok()?])
}

/// The `window_frame` object in a settings file (an error if there is none).
fn saved_frame(path: &std::path::Path) -> Result<serde_json::Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("reading settings.json: {e}"))?;
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("settings.json: {e}"))?;
    match v.get("window_frame") {
        Some(f) if f.is_object() => Ok(f.clone()),
        other => Err(format!(
            "settings.json has no window_frame (found {other:?})"
        )),
    }
}

/// Moves and resizes the main window to a frame that is not the default, so the relaunch has
/// something to restore. Returns the frame it ended up at.
async fn move_main(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<[f32; 4], String> {
    let before = main_frame(ws, cx)?;
    let ns = super::window_frame(main);
    // Nudge the origin and shrink by a clear margin (the minimum size is 960x600). The bottom edge
    // goes up (AppKit's y axis points up): a frame that reaches under the Dock is moved on screen
    // by `window_frame::restore`, so it would rightly not come back unchanged.
    // On a small display it is also kept inside the visible area, for the same reason.
    // SAFETY: AppKit getters on the live window and its screen, on the main thread.
    let visible: CGRect = unsafe {
        let screen: *mut AnyObject = msg_send![&*main.window, screen];
        if screen.is_null() {
            return Err("the main window is on no screen".into());
        }
        msg_send![screen, visibleFrame]
    };
    let size = objc2_core_foundation::CGSize {
        width: (ns.size.width - 140.0).max(f64::from(cad_ui::tokens::WINDOW_MIN.0)),
        height: (ns.size.height - 90.0).max(f64::from(cad_ui::tokens::WINDOW_MIN.1)),
    };
    let inside = |at: f64, len: f64, from: f64, room: f64| at.min(from + room - len).max(from);
    let frame = CGRect {
        origin: objc2_core_foundation::CGPoint {
            x: inside(
                ns.origin.x + 36.0,
                size.width,
                visible.origin.x,
                visible.size.width,
            ),
            y: inside(
                ns.origin.y + 28.0,
                size.height,
                visible.origin.y,
                visible.size.height,
            ),
        },
        size,
    };
    // SAFETY: AppKit call on the main thread with a valid frame.
    unsafe {
        let _: () = msg_send![&*main.window, setFrame: frame, display: true, animate: false];
    }
    for _ in 0..60 {
        sleep(cx, 50).await;
        let now = main_frame(ws, cx)?;
        if now.iter().zip(before).any(|(a, b)| (a - b).abs() > 0.5) {
            // Past `window_frame::SETTLE`, so the settings have the new frame.
            sleep(cx, 500).await;
            return main_frame(ws, cx);
        }
    }
    Err(format!(
        "the main window did not move or resize from {before:?}"
    ))
}

/// Runs a child copy of this executable on a copy of the settings folder and checks that it
/// comes up in the saved theme (Dark) and at the main window's saved frame (moved and resized
/// first, so it is not the default).
async fn relaunch_check(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let moved = move_main(main, ws, cx).await?;
    cx.update(|_, cx| crate::settings::app::flush_global(cx))
        .map_err(|e| e.to_string())?;
    if saved_theme().as_deref() != Some("dark") {
        return Err(format!(
            "before the relaunch settings.json says {:?}, want dark",
            saved_theme()
        ));
    }
    let source = store::config_dir();
    let saved = saved_frame(&source.join(store::FILE_NAME))?;
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "{}.relaunch-{}",
        crate::identity::BUNDLE_ID,
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&scratch.0);
    std::fs::create_dir_all(&scratch.0).map_err(|e| format!("relaunch folder: {e}"))?;
    std::fs::copy(
        source.join(store::FILE_NAME),
        scratch.0.join(store::FILE_NAME),
    )
    .map_err(|e| format!("copying settings.json: {e}"))?;
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let dir = scratch.0.clone();
    let line = cx
        .background_executor()
        .spawn(async move { run_child(&exe, &dir) })
        .await?;
    println!("selftest: relaunch with the saved settings {saved}: {line}");
    if !line.contains("pref=Dark")
        || !line.contains("dark=true")
        || !line.contains("viewport_dark=true")
    {
        return Err(format!("the relaunch did not come back in Dark: {line}"));
    }
    // The saved window frame comes back: the same origin and size as the moved main window.
    let reported = parse_frame(&line).ok_or_else(|| format!("no frame in the report: {line}"))?;
    if reported
        .iter()
        .zip(moved)
        .any(|(got, want)| (got - want).abs() > 2.0)
    {
        return Err(format!(
            "the relaunched window is at {reported:?}, the saved frame was {moved:?}"
        ));
    }
    println!("selftest: the relaunched window came back at {reported:?} (x, y, w, h)");
    Ok(())
}

/// Runs the child to completion (at most 30 s) and returns its `RELAUNCH_THEME` line. Its output
/// is read on a thread, so a chatty child can never fill the pipe and stall.
fn run_child(exe: &std::path::Path, dir: &std::path::Path) -> Result<String, String> {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    let mut child = Command::new(exe)
        .env("SELFTEST_RELAUNCH", "1")
        .env(store::CONFIG_DIR_ENV, dir)
        .env_remove("SELFTEST")
        .env_remove("THEME")
        .env_remove("RUN_SECS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("starting the relaunch: {e}"))?;
    let reader = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut out = String::new();
            let _ = stdout.read_to_string(&mut out);
            out
        })
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < Duration::from_secs(30) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the relaunch did not report within 30 s".into());
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("waiting for the relaunch: {e}"));
            }
        }
    };
    let out = reader.and_then(|r| r.join().ok()).unwrap_or_default();
    out.lines()
        .find(|l| l.starts_with("RELAUNCH_"))
        .map(str::to_owned)
        .ok_or_else(|| format!("the relaunch ({status}) printed no RELAUNCH_THEME line: {out:?}"))
}
