//! SELFTEST of the native menu bar (task 2.31). Walks `NSApp.mainMenu` with `AppKit`'s own
//! validation (`-[NSMenu update]`), checks it against the registry model (titles, order, key
//! equivalents, enabled state, check marks), and performs a safe subset of items with
//! `-[NSMenu performActionForItemAtIndex:]`: the theme trio, the palette, Settings (checked in
//! depth by `settings`), About (then
//! File > Close window on the About panel), View toggles and Zoom to fit. Cut, Copy, Paste and
//! Select all are driven in a real text field, both by synthetic key events and from the menu.
//! Hide, Hide others, Show all, Quit, Minimize and Zoom are checked but never performed.
//!
//! Every function here that touches `AppKit` runs on the main thread (GPUI's foreground
//! executor) and outside any GPUI borrow: menu validation and actions call back into GPUI, which
//! borrows the app itself.

use super::{Ns, deliver, is_key, sleep, snap, uptime};
use crate::commands::menu::{self, MenuNode};
use crate::commands::{Category, CommandSpec};
use crate::workspace::{AppCommandLog, ThemePref, Workspace, theme_command};
use cad_ui::shell::{Panel, PanelIntent, Region};
use cad_ui::widgets;
use gpui::{
    AppContext as _, AsyncWindowContext, Bounds, ClipboardItem, Context, Entity, IntoElement,
    ParentElement as _, Render, Styled as _, WeakEntity, Window, WindowBounds, WindowOptions, div,
    px, size,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, class, msg_send};
use objc2_app_kit::{
    NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardItem,
    NSPasteboardWriting,
};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::{NSArray, NSString};

const KEY_DOWN: u64 = 10;
const KEY_UP: u64 = 11;
const COMMAND_FLAG: u64 = 1 << 20;
const PROBE_TEXT: &str = "cadApp edit probe";
const SENTINEL: &str = "selftest clipboard sentinel";

fn mtm() -> Result<MainThreadMarker, String> {
    MainThreadMarker::new().ok_or_else(|| "menu check off the main thread".to_owned())
}

pub(super) fn main_menu() -> Result<Retained<NSMenu>, String> {
    NSApplication::sharedApplication(mtm()?)
        .mainMenu()
        .ok_or_else(|| "NSApp has no main menu".to_owned())
}

pub(super) fn items(menu: &NSMenu) -> Vec<Retained<NSMenuItem>> {
    (0..menu.numberOfItems())
        .filter_map(|i| menu.itemAtIndex(i))
        .collect()
}

/// A top-level menu by its title, or a submenu inside `parent` by its item title.
pub(super) fn submenu(parent: &NSMenu, title: &str) -> Result<Retained<NSMenu>, String> {
    items(parent)
        .into_iter()
        .find(|i| i.title().to_string() == title)
        .and_then(|i| i.submenu())
        .ok_or_else(|| format!("no submenu {title:?} in {:?}", parent.title().to_string()))
}

pub(super) fn top(category: Category) -> Result<Retained<NSMenu>, String> {
    submenu(&*main_menu()?, category.title())
}

/// The item's index and the item, after `AppKit` validation has set its enabled state.
pub(super) fn find(menu: &NSMenu, title: &str) -> Result<(isize, Retained<NSMenuItem>), String> {
    menu.update();
    (0..menu.numberOfItems())
        .find_map(|i| {
            menu.itemAtIndex(i)
                .filter(|it| it.title().to_string() == title)
                .map(|it| (i, it))
        })
        .ok_or_else(|| format!("no item {title:?} in {:?}", menu.title().to_string()))
}

pub(super) fn enabled(menu: &NSMenu, title: &str) -> Result<bool, String> {
    Ok(find(menu, title)?.1.isEnabled())
}

pub(super) fn expect_enabled(
    menu: &NSMenu,
    title: &str,
    want: bool,
    when: &str,
) -> Result<(), String> {
    let got = enabled(menu, title)?;
    if got == want {
        Ok(())
    } else {
        Err(format!(
            "{} > {title} enabled={got}, want {want} ({when})",
            menu.title()
        ))
    }
}

/// Performs an item as a click would, after checking that validation enables it.
pub(super) fn perform(menu: &NSMenu, title: &str) -> Result<(), String> {
    let (index, item) = find(menu, title)?;
    if !item.isEnabled() {
        return Err(format!("{} > {title} is disabled", menu.title()));
    }
    menu.performActionForItemAtIndex(index);
    Ok(())
}

/// The key equivalent as GPUI keystroke parts, or `None` for no key equivalent.
fn key_equivalent(item: &NSMenuItem) -> Option<(gpui::Modifiers, String)> {
    let key = item.keyEquivalent().to_string();
    let mut chars = key.chars();
    let first = chars.next()?;
    let mask = item.keyEquivalentModifierMask();
    let key = match u32::from(first) {
        // NSF1FunctionKey ..= NSF12FunctionKey.
        c @ 0xF704..=0xF70F if chars.next().is_none() => format!("f{}", c - 0xF704 + 1),
        _ => key.to_lowercase(),
    };
    Some((
        gpui::Modifiers {
            platform: mask.contains(NSEventModifierFlags::Command),
            control: mask.contains(NSEventModifierFlags::Control),
            alt: mask.contains(NSEventModifierFlags::Option),
            shift: mask.contains(NSEventModifierFlags::Shift),
            function: false,
        },
        key,
    ))
}

fn fmt_key(k: Option<&(gpui::Modifiers, String)>) -> String {
    let Some((m, key)) = k else {
        return String::new();
    };
    let mut s = String::from(" ");
    for (on, glyph) in [
        (m.control, "⌃"),
        (m.alt, "⌥"),
        (m.shift, "⇧"),
        (m.platform, "⌘"),
    ] {
        if on {
            s.push_str(glyph);
        }
    }
    s.push_str(&key.to_uppercase());
    s
}

/// Prints the whole validated tree, one line per item.
fn dump(menu: &NSMenu, path: &str) {
    menu.update();
    for item in items(menu) {
        if item.isSeparatorItem() {
            println!("selftest: menu {path} > ----");
            continue;
        }
        let title = item.title().to_string();
        let here = if path.is_empty() {
            title.clone()
        } else {
            format!("{path} > {title}")
        };
        if let Some(sub) = item.submenu() {
            if !path.is_empty() {
                println!("selftest: menu {here} ▸");
            }
            dump(&sub, &here);
            continue;
        }
        println!(
            "selftest: menu {here}{}{}{}",
            fmt_key(key_equivalent(&item).as_ref()),
            if item.state() == 1 { " [checked]" } else { "" },
            if item.isEnabled() { "" } else { " [disabled]" },
        );
    }
}

fn expected_key(keys: Option<&'static str>) -> Result<Option<(gpui::Modifiers, String)>, String> {
    keys.map(|k| {
        gpui::Keystroke::parse(k)
            .map(|k| (k.modifiers, k.key))
            .map_err(|e| format!("{k}: {e}"))
    })
    .transpose()
}

/// One model item's acceptable menu titles (a panel toggle shows Show or Hide) and expected key
/// equivalent (separators excluded).
fn model_entries(node: &MenuNode) -> Option<(Vec<String>, Option<&'static str>)> {
    let binding = |c: &CommandSpec| c.default_binding.map(|b| b.keys);
    match node {
        MenuNode::Command(c) => {
            let titles = match (
                menu::toggle_title(c.id, true),
                menu::toggle_title(c.id, false),
            ) {
                (Some(hide), Some(show)) => vec![hide.to_owned(), show.to_owned()],
                _ => vec![menu::menu_title(c, None)],
            };
            Some((titles, binding(c)))
        }
        MenuNode::Native(n) => Some((vec![n.title().to_owned()], n.keys())),
        MenuNode::Submenu { title, .. } => Some((vec![menu::title_case(title)], None)),
        MenuNode::Services => Some((vec![menu::SERVICES_TITLE.to_owned()], None)),
        MenuNode::Separator => None,
    }
}

/// The installed bar matches the registry model: same top-level menus in order; in each, the
/// model's items appear in order (`AppKit` may add its own, such as the window list), with the
/// model's key equivalents; the Appearance submenu holds the theme trio.
fn structure_check() -> Result<(), String> {
    let tree = menu::menu_tree(|_| true);
    let bar = main_menu()?;
    let titles: Vec<String> = items(&bar).iter().map(|i| i.title().to_string()).collect();
    let want: Vec<&str> = tree.iter().map(|m| m.category.title()).collect();
    if titles != want {
        return Err(format!("menu bar {titles:?}, want {want:?}"));
    }
    let mut checked_items = 0;
    for m in &tree {
        let ns = top(m.category)?;
        let ns_items = items(&ns);
        let mut cursor = 0;
        for node in &m.items {
            let Some((titles, keys)) = model_entries(node) else {
                continue;
            };
            let title = titles.join(" / ");
            let Some(offset) = ns_items[cursor..]
                .iter()
                .position(|i| titles.contains(&i.title().to_string()))
            else {
                return Err(format!(
                    "{} > {title} missing or out of order",
                    m.category.title()
                ));
            };
            let item = &ns_items[cursor + offset];
            cursor += offset + 1;
            if matches!(node, MenuNode::Command(_) | MenuNode::Native(_)) {
                let got = key_equivalent(item);
                let want = expected_key(keys)?;
                if got != want {
                    return Err(format!(
                        "{} > {title}: key equivalent {:?}, want {:?}",
                        m.category.title(),
                        fmt_key(got.as_ref()),
                        fmt_key(want.as_ref())
                    ));
                }
                checked_items += 1;
            }
            if let MenuNode::Submenu { items: subs, .. } = node {
                let sub = submenu(&ns, &title)?;
                let got: Vec<String> = items(&sub).iter().map(|i| i.title().to_string()).collect();
                let want: Vec<String> = subs.iter().map(|c| menu::menu_title(c, None)).collect();
                if got != want {
                    return Err(format!("{title} submenu {got:?}, want {want:?}"));
                }
            }
        }
    }
    // GPUI doesn't register the Help menu; the workspace does, so macOS adds its search field.
    let help = NSApplication::sharedApplication(mtm()?)
        .helpMenu()
        .map(|m| m.title().to_string());
    if help.as_deref() != Some(Category::Help.title()) {
        return Err(format!("NSApp.helpMenu is {help:?}, want the Help menu"));
    }
    println!(
        "selftest: menu bar matches the registry ({checked_items} items, key equivalents ok, Help is NSApp.helpMenu)"
    );
    Ok(())
}

/// The theme item that is checked, failing if there isn't exactly one.
fn checked_theme() -> Result<String, String> {
    let appearance = submenu(&*top(Category::View)?, "Appearance")?;
    let on: Vec<String> = items(&appearance)
        .iter()
        .filter(|i| i.state() == 1)
        .map(|i| i.title().to_string())
        .collect();
    match on.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(format!(
            "Appearance check marks on {on:?}, want exactly one"
        )),
    }
}

fn theme_title(pref: ThemePref) -> Result<String, String> {
    crate::commands::get(theme_command(pref))
        .map(|c| menu::menu_title(c, None))
        .ok_or_else(|| format!("no theme command for {pref:?}"))
}

/// View > Appearance: choosing each theme from the menu changes the theme, and the check mark
/// follows (GPUI fixes it when the bar is built, so the shell rebuilds the bar).
async fn theme_check(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let start = ws
        .read_with(cx, |w, _| w.theme_pref())
        .map_err(|e| e.to_string())?;
    if checked_theme()? != theme_title(start)? {
        return Err(format!(
            "Appearance shows {:?} checked, but the theme is {start:?}",
            checked_theme()?
        ));
    }
    for (pref, want_dark) in [
        (ThemePref::Dark, Some(true)),
        (ThemePref::System, None),
        (ThemePref::Light, Some(false)),
    ] {
        let title = theme_title(pref)?;
        perform(&*submenu(&*top(Category::View)?, "Appearance")?, &title)?;
        let mut ok = false;
        for _ in 0..40 {
            sleep(cx, 25).await;
            let (now, dark) = ws
                .read_with(cx, |w, _| (w.theme_pref(), w.is_dark()))
                .map_err(|e| e.to_string())?;
            let shown = snap(cx, ws)?.dark;
            if now == pref
                && want_dark.is_none_or(|d| d == dark && d == shown)
                && checked_theme()? == title
            {
                ok = true;
                break;
            }
        }
        if !ok {
            return Err(format!(
                "View > Appearance > {title}: theme {:?}, checked {:?}, app commands {:?}",
                ws.read_with(cx, |w, _| w.theme_pref())
                    .map_err(|e| e.to_string())?,
                checked_theme()?,
                command_log(cx)?
            ));
        }
        println!("selftest: View > Appearance > {title}: theme {pref:?}, check mark moved");
    }
    Ok(())
}

pub(super) fn command_log(cx: &mut AsyncWindowContext) -> Result<AppCommandLog, String> {
    cx.update(|_, cx| {
        cx.try_global::<AppCommandLog>()
            .copied()
            .unwrap_or_default()
    })
    .map_err(|e| e.to_string())
}

/// Performs an `app.*` item and checks that the global listener ran it.
pub(super) async fn global_item(
    cx: &mut AsyncWindowContext,
    menu: &NSMenu,
    title: &str,
    id: &str,
) -> Result<(), String> {
    let before = command_log(cx)?;
    perform(menu, title)?;
    sleep(cx, 50).await;
    let after = command_log(cx)?;
    if after.runs != before.runs + 1
        || after.last.map(crate::commands::CommandId::as_str) != Some(id)
    {
        return Err(format!(
            "{title} did not reach `{id}` ({before:?} -> {after:?})"
        ));
    }
    Ok(())
}

pub(super) fn key_window_ptr() -> *mut AnyObject {
    // SAFETY: AppKit getter on the main thread.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        msg_send![app, keyWindow]
    }
}

/// The key window's number, if a window is key.
pub(super) fn key_window_number() -> Option<isize> {
    let w = key_window_ptr();
    if w.is_null() {
        return None;
    }
    // SAFETY: AppKit getter on a live window on the main thread.
    let number: isize = unsafe { msg_send![w, windowNumber] };
    Some(number)
}

/// The key window as an [`Ns`], for event delivery.
pub(super) fn key_ns() -> Option<Ns> {
    let w = key_window_ptr();
    if w.is_null() {
        return None;
    }
    // SAFETY: AppKit getters on a live window on the main thread; `retain` keeps it alive.
    unsafe {
        let content: *mut AnyObject = msg_send![w, contentView];
        if content.is_null() {
            return None;
        }
        let number: isize = msg_send![w, windowNumber];
        Some(Ns {
            window: Retained::retain(w)?,
            number,
        })
    }
}

/// Makes `ns` key again (after a panel or the probe window), retrying for up to 3 s.
pub(super) async fn rekey(ns: &Ns, cx: &mut AsyncWindowContext) -> Result<(), String> {
    for _ in 0..30 {
        if is_key(ns) {
            return Ok(());
        }
        // SAFETY: AppKit calls on the main thread.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
            let _: () =
                msg_send![&*ns.window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
        }
        sleep(cx, 100).await;
    }
    Err("the window did not become key again".into())
}

/// A real ⌘-key press (`keyDown` then `keyUp`) through `-[NSApplication sendEvent:]`, the path
/// hardware key events take: the window's key-equivalent handling first, then the menu bar.
pub(super) fn cmd_key(ns: &Ns, chars: &str, key_code: u16) {
    key_event(ns, chars, key_code, COMMAND_FLAG);
}

/// A key press with no modifiers (typing, Return, Escape).
pub(super) fn plain_key(ns: &Ns, chars: &str, key_code: u16) {
    key_event(ns, chars, key_code, 0);
}

fn key_event(ns: &Ns, chars: &str, key_code: u16, flags: u64) {
    let s = NSString::from_str(chars);
    for kind in [KEY_DOWN, KEY_UP] {
        // SAFETY: NSEvent factory with valid arguments on the main thread; returns an
        // autoreleased event we retain.
        let event: Option<Retained<AnyObject>> = unsafe {
            msg_send![class!(NSEvent), keyEventWithType: kind, location: CGPoint { x: 0.0, y: 0.0 },
                modifierFlags: flags, timestamp: uptime(), windowNumber: ns.number,
                context: std::ptr::null_mut::<AnyObject>(), characters: &*s,
                charactersIgnoringModifiers: &*s, isARepeat: false, keyCode: key_code]
        };
        if let Some(event) = event {
            deliver(ns, &event);
        }
    }
}

/// A one-field window: the real text input (gpui-component's engine through `cad_ui`).
struct EditProbe {
    input: Entity<widgets::InputState>,
}

impl Render for EditProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(16.))
            .child(widgets::text_core(&self.input, "Edit probe".into(), false, false).w_full())
    }
}

fn clipboard_text(cx: &mut AsyncWindowContext) -> Result<Option<String>, String> {
    cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()))
        .map_err(|e| e.to_string())
}

fn set_clipboard(cx: &mut AsyncWindowContext, text: &str) -> Result<(), String> {
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned())))
        .map_err(|e| e.to_string())
}

fn probe_value(
    cx: &mut AsyncWindowContext,
    input: &Entity<widgets::InputState>,
) -> Result<String, String> {
    cx.update(|_, cx| input.read(cx).value().to_string())
        .map_err(|e| e.to_string())
}

/// Waits up to 1 s for the field and the clipboard to reach the wanted values.
async fn expect_edit(
    cx: &mut AsyncWindowContext,
    input: &Entity<widgets::InputState>,
    step: &str,
    value: &str,
    clipboard: &str,
) -> Result<(), String> {
    for _ in 0..40 {
        if probe_value(cx, input)? == value && clipboard_text(cx)?.as_deref() == Some(clipboard) {
            println!("selftest: {step}: field {value:?}, clipboard {clipboard:?}");
            return Ok(());
        }
        sleep(cx, 25).await;
    }
    Err(format!(
        "{step}: field {:?} (want {value:?}), clipboard {:?} (want {clipboard:?})",
        probe_value(cx, input)?,
        clipboard_text(cx)?
    ))
}

/// Cut, Copy, Paste and Select all in a focused text field, by keyboard and from the Edit menu,
/// in a second window (the Settings window has no text field, so a probe window stands in for the
/// Edit items). With that window key the main-window items grey out and the global ones stay
/// enabled. The window vetoes closing, so
/// File > Close Window must leave it open (the veto is honoured only if `performClose:` runs
/// outside GPUI's app borrow).
async fn edit_check(main: &Ns, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let slot: std::rc::Rc<std::cell::RefCell<Option<Entity<widgets::InputState>>>> =
        std::rc::Rc::default();
    let fill = std::rc::Rc::clone(&slot);
    let handle = cx
        .update(|_, cx| {
            let bounds = Bounds::centered(None, size(px(420.), px(120.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..WindowOptions::default()
                },
                move |window, cx| {
                    window.on_window_should_close(cx, |_, _| false);
                    let input = cx.new(|cx| widgets::new_input_state(window, cx));
                    *fill.borrow_mut() = Some(input.clone());
                    let probe = cx.new(|_| EditProbe { input });
                    cx.new(|cx| cad_ui::Root::new(probe, window, cx))
                },
            )
        })
        .map_err(|e| e.to_string())?
        .await
        .map_err(|e| e.to_string())?;
    let input = slot
        .borrow()
        .clone()
        .ok_or("the probe window has no input")?;
    let result = edit_steps(main, cx, &handle, &input).await;
    let removed = handle
        .update(cx, |_, window, _| window.remove_window())
        .map_err(|e| format!("closing the probe window: {e}"));
    if let Err(e) = &removed {
        println!("selftest: {e}");
    }
    sleep(cx, 200).await;
    let rekeyed = rekey(main, cx).await;
    // The step's own failure comes first; cleanup failures are added, never swallowed.
    let cleanup: Vec<String> = [removed.err(), rekeyed.err()]
        .into_iter()
        .flatten()
        .collect();
    match (result, cleanup.is_empty()) {
        (Ok(()), true) => Ok(()),
        (Ok(()), false) => Err(cleanup.join("; ")),
        (Err(e), true) => Err(e),
        (Err(e), false) => Err(format!("{e} (cleanup also failed: {})", cleanup.join("; "))),
    }
}

async fn edit_steps(
    main: &Ns,
    cx: &mut AsyncWindowContext,
    handle: &gpui::WindowHandle<cad_ui::Root>,
    input: &Entity<widgets::InputState>,
) -> Result<(), String> {
    let mut probe = None;
    for _ in 0..30 {
        sleep(cx, 100).await;
        let _ = handle.update(cx, |_, window, cx| {
            input.update(cx, |s, cx| {
                if s.value().is_empty() {
                    s.set_value(PROBE_TEXT, window, cx);
                }
                s.focus(window, cx);
            });
            window.activate_window();
        });
        if let Some(ns) = key_ns()
            && ns.number != main.number
        {
            probe = Some(ns);
            break;
        }
    }
    let probe = probe.ok_or("the probe window did not become key")?;
    sleep(cx, 200).await;
    let edit = top(Category::Edit)?;
    for title in ["Cut", "Copy", "Paste", "Select All", "Undo", "Redo"] {
        expect_enabled(&edit, title, true, "a text field has focus")?;
    }
    let view = top(Category::View)?;
    for title in ["Hide Sidebar", "Hide Inspector", "Zoom to Fit"] {
        expect_enabled(&view, title, false, "another window is key")?;
    }
    expect_enabled(&view, "Command Palette", true, "another window is key")?;
    expect_enabled(
        &*submenu(&view, "Appearance")?,
        "Dark",
        true,
        "another window is key",
    )?;
    let app = top(Category::App)?;
    for title in ["Settings…", "About cadApp", "Quit cadApp"] {
        expect_enabled(&app, title, true, "another window is key")?;
    }
    println!(
        "selftest: with a text field focused in another window, Edit items enabled, main-window items greyed, app items enabled"
    );

    // Keyboard: ⌘A ⌘C, then ⌘X, then ⌘V (keyCodes 0, 8, 7, 9).
    set_clipboard(cx, SENTINEL)?;
    cmd_key(&probe, "a", 0);
    cmd_key(&probe, "c", 8);
    expect_edit(cx, input, "⌘A ⌘C", PROBE_TEXT, PROBE_TEXT).await?;
    cmd_key(&probe, "x", 7);
    expect_edit(cx, input, "⌘X", "", PROBE_TEXT).await?;
    cmd_key(&probe, "v", 9);
    expect_edit(cx, input, "⌘V", PROBE_TEXT, PROBE_TEXT).await?;

    // The same from the Edit menu (native selectors cut:, copy:, paste:, selectAll:).
    set_clipboard(cx, SENTINEL)?;
    perform(&edit, "Select All")?;
    perform(&edit, "Copy")?;
    expect_edit(cx, input, "Edit > Select All, Copy", PROBE_TEXT, PROBE_TEXT).await?;
    perform(&edit, "Cut")?;
    expect_edit(cx, input, "Edit > Cut", "", PROBE_TEXT).await?;
    perform(&edit, "Paste")?;
    expect_edit(cx, input, "Edit > Paste", PROBE_TEXT, PROBE_TEXT).await?;

    // File > Close Window on a window whose should-close handler says no: it stays open.
    perform(&*top(Category::File)?, "Close Window")?;
    sleep(cx, 400).await;
    let alive = handle.update(cx, |_, _, _| ()).is_ok();
    if !alive || key_window_number() != Some(probe.number) {
        return Err(format!(
            "File > Close Window ignored the window's should-close veto (alive={alive})"
        ));
    }
    println!("selftest: File > Close Window honoured the probe window's should-close veto");
    Ok(())
}

fn zoom_count(ws: &WeakEntity<Workspace>, cx: &mut AsyncWindowContext) -> Result<u32, String> {
    ws.read_with(cx, |w, cx| w.viewport.read(cx).zoom_to_fit_count())
        .map_err(|e| e.to_string())
}

fn focus(ws: &WeakEntity<Workspace>, cx: &mut AsyncWindowContext, r: Region) -> Result<(), String> {
    ws.update_in(cx, |w, window, cx| w.focus_region(r, window, cx))
        .map_err(|e| e.to_string())
}

fn inspector_shown(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<bool, String> {
    ws.read_with(cx, |w, _| w.region_bounds.get(Region::Inspector).is_some())
        .map_err(|e| e.to_string())
}

/// Whether the View menu currently has an item with this title.
fn view_has(title: &str) -> Result<bool, String> {
    Ok(find(&*top(Category::View)?, title).is_ok())
}

/// Waits up to 1 s for the View menu to show `title` (the bar is rebuilt after a render).
async fn wait_view_title(cx: &mut AsyncWindowContext, title: &str) -> Result<(), String> {
    for _ in 0..40 {
        if view_has(title)? {
            return Ok(());
        }
        sleep(cx, 25).await;
    }
    Err(format!("View menu never showed {title:?}"))
}

/// View items: Zoom to Fit works wherever focus is in the main window (menu and real ⌘0, exactly
/// once each), and the panel toggles show what they will do, flipping Hide/Show as the panel
/// closes and opens.
async fn view_check(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    for region in [Region::Sidebar, Region::Viewport] {
        focus(ws, cx, region)?;
        sleep(cx, 100).await;
        let view = top(Category::View)?;
        expect_enabled(&view, "Zoom to Fit", true, "the main window is key")?;
        for title in ["Hide Sidebar", "Hide Inspector", "Hide Timeline"] {
            expect_enabled(&view, title, true, "the main window is key")?;
        }
        let c0 = zoom_count(ws, cx)?;
        perform(&view, "Zoom to Fit")?;
        sleep(cx, 100).await;
        let c1 = zoom_count(ws, cx)?;
        cmd_key(main, "0", 29);
        sleep(cx, 150).await;
        let c2 = zoom_count(ws, cx)?;
        println!("selftest: {region:?} focused: View > Zoom to Fit {c0}->{c1}, real ⌘0 {c1}->{c2}");
        if c1 != c0 + 1 || c2 != c1 + 1 {
            return Err(format!(
                "with the {region:?} focused, Zoom to Fit from the menu or ⌘0 did not run exactly once"
            ));
        }
    }
    perform(&*top(Category::View)?, "Hide Inspector")?;
    sleep(cx, 250).await;
    let hidden = !inspector_shown(ws, cx)?;
    wait_view_title(cx, "Show Inspector").await?;
    if view_has("Hide Inspector")? {
        return Err("the View menu shows both Show and Hide Inspector".into());
    }
    perform(&*top(Category::View)?, "Show Inspector")?;
    sleep(cx, 250).await;
    if !hidden || !inspector_shown(ws, cx)? {
        return Err("View > Hide/Show Inspector did not hide and show the inspector".into());
    }
    wait_view_title(cx, "Hide Inspector").await?;
    println!(
        "selftest: View > Hide Inspector hid it and the item became Show Inspector; Show Inspector brought it back and the title flipped back"
    );
    ws.update(cx, |w, cx| {
        w.app.update(cx, |a, cx| {
            a.panels.set_intent(Panel::Inspector, PanelIntent::Open);
            cx.notify();
        });
    })
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Whether the key window covers its screen's whole visible area (no menu bar, no Dock).
fn fills_the_screen() -> bool {
    let window = key_window_ptr();
    if window.is_null() {
        return false;
    }
    // SAFETY: AppKit getters on the live key window and its screen, on the main thread.
    let (frame, visible): (CGRect, CGRect) = unsafe {
        let screen: *mut AnyObject = msg_send![window, screen];
        if screen.is_null() {
            return false;
        }
        (msg_send![window, frame], msg_send![screen, visibleFrame])
    };
    (frame.size.width - visible.size.width).abs() < 1.0
        && (frame.size.height - visible.size.height).abs() < 1.0
}

/// Window > Zoom on the main window: the layout and the presented viewport follow the new size,
/// then a second Zoom restores it (the resize callbacks reach GPUI because `performZoom:` runs
/// outside its app borrow).
async fn window_zoom_check(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let settled = |s: &super::Snap| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let want = (
            (f32::from(s.bounds.size.width) * s.scale).round() as u32,
            (f32::from(s.bounds.size.height) * s.scale).round() as u32,
        );
        s.size_px == want
    };
    // Either side: on a small display Zoom may change only the height.
    let resized = |a: &super::Snap, b: &super::Snap| {
        let (a, b) = (a.bounds.size, b.bounds.size);
        (f32::from(a.width) - f32::from(b.width)).abs() > 1.0
            || (f32::from(a.height) - f32::from(b.height)).abs() > 1.0
    };
    let saved = |cx: &mut AsyncWindowContext| {
        cx.update(|_, cx| {
            crate::settings::app::global(cx)
                .and_then(|m| m.read(cx).settings().window_frame.clone())
        })
        .map_err(|e| e.to_string())
    };
    let before = snap(cx, ws)?;
    let mut remembered = saved(cx)?;
    let opened_zoomed = cx
        .update(|window, _| crate::native::is_zoomed(window))
        .map_err(|e| e.to_string())?;
    let mut start_zoomed = opened_zoomed;
    let mut states = 0;
    let mut sizes = Vec::new();
    for pass in 0..2 {
        let start = snap(cx, ws)?;
        perform(&*top(Category::Window)?, "Zoom")?;
        for _ in 0..80 {
            sleep(cx, 25).await;
            let now = snap(cx, ws)?;
            let moved = resized(&start, &now);
            if moved && settled(&now) {
                break;
            }
        }
        // Let the animation finish, then require agreement once more.
        sleep(cx, 400).await;
        let now = snap(cx, ws)?;
        let still = !resized(&start, &now);
        if pass == 0 && start_zoomed && still && settled(&now) && fills_the_screen() {
            // A small display: the window opened filling the screen, so there is no other size.
            println!("selftest: Window > Zoom skipped: the window already fills the display");
            return Ok(());
        }
        sizes.push(now.size_px);
        if !settled(&now) || still {
            return Err(format!(
                "Window > Zoom (pass {pass}): viewport {:?} -> {:?}, presented {:?}",
                start.bounds.size, now.bounds.size, now.size_px
            ));
        }
        // A zoomed window leaves the remembered frame alone; an ordinary one is remembered. (On a
        // small display the default window starts zoomed, so the order of the two varies.)
        let (zoomed, now) = cx
            .update(|window, _| (crate::native::is_zoomed(window), window.bounds()))
            .map_err(|e| e.to_string())?;
        let frame = saved(cx)?;
        let same_as_window = frame.as_ref().is_some_and(|f| {
            (f.width() - f64::from(f32::from(now.size.width))).abs() < 1.0
                && (f.height() - f64::from(f32::from(now.size.height))).abs() < 1.0
        });
        if zoomed != start_zoomed {
            states += 1;
        }
        start_zoomed = zoomed;
        if (zoomed && frame != remembered) || (!zoomed && !same_as_window) {
            return Err(format!(
                "after Zoom pass {pass} (zoomed={zoomed}, window {:?}) the remembered frame is {frame:?}, before it {remembered:?}",
                now.size
            ));
        }
        println!("selftest: Zoom pass {pass}: zoomed={zoomed}, remembered frame {frame:?}");
        remembered = frame;
    }
    if states != 2 {
        return Err(format!(
            "Window > Zoom changed the zoomed state {states} times, want 2"
        ));
    }
    let after = snap(cx, ws)?;
    println!(
        "selftest: Window > Zoom: presented {:?} -> {:?} -> {:?} (layout and drawable agree each time)",
        before.size_px, sizes[0], sizes[1]
    );
    // A window that opened zoomed on a small display can be a few points short of AppKit's own zoomed
    // frame, so it may come back larger (never smaller). The state count above shows it is zoomed.
    let (was, is) = (before.bounds.size, after.bounds.size);
    let smaller = f32::from(is.width) < f32::from(was.width) - 1.0
        || f32::from(is.height) < f32::from(was.height) - 1.0;
    if smaller || (!opened_zoomed && resized(&before, &after)) {
        return Err(format!(
            "the second Window > Zoom did not restore the window size: viewport {was:?} -> {is:?}, opened zoomed: {opened_zoomed}"
        ));
    }
    Ok(())
}

/// The state of the command palette: whether it is open, which row is highlighted, how many rows
/// it lists, and whether the search field has keyboard focus.
struct PaletteSnap {
    open: bool,
    rows: usize,
    selected: Option<String>,
    field_focused: bool,
    query: String,
}

fn palette_snap(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<PaletteSnap, String> {
    ws.update_in(cx, |w, window, cx| {
        let open = w.palette_open();
        match w.palette() {
            Some(p) => {
                let field_focused = p.read(cx).input_focus(cx).is_focused(window);
                let p = p.read(cx);
                PaletteSnap {
                    open,
                    rows: p.visible_ids().len(),
                    selected: p.selected_id().map(|s| s.to_string()),
                    field_focused,
                    query: p.query().to_owned(),
                }
            }
            None => PaletteSnap {
                open,
                rows: 0,
                selected: None,
                field_focused: false,
                query: String::new(),
            },
        }
    })
    .map_err(|e| e.to_string())
}

/// Waits up to 1.5 s for the palette to be open (or closed).
async fn wait_palette(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    open: bool,
    what: &str,
) -> Result<PaletteSnap, String> {
    for _ in 0..30 {
        sleep(cx, 50).await;
        let s = palette_snap(ws, cx)?;
        if s.open == open {
            sleep(cx, 100).await;
            return palette_snap(ws, cx);
        }
    }
    Err(format!(
        "{what}: the palette did not {}",
        if open { "open" } else { "close" }
    ))
}

/// The command palette (task 2.30): View > Command Palette and a real ⌘K open it with the search
/// field focused; the menu item toggles it closed; Escape closes it and focus returns to the
/// region that had it; typing "dark" and Return runs `app.theme_dark`; Help > Keyboard
/// Shortcuts opens it too.
async fn palette_check(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    focus(ws, cx, Region::Sidebar)?;
    sleep(cx, 100).await;
    let first_pref = ws
        .read_with(cx, |w, _| w.theme_pref())
        .map_err(|e| e.to_string())?;

    // View > Command Palette opens it, with the search field focused and rows listed.
    global_item(
        cx,
        &*top(Category::View)?,
        "Command Palette",
        "app.command_palette",
    )
    .await?;
    let s = wait_palette(ws, cx, true, "View > Command Palette").await?;
    if !s.field_focused || s.rows == 0 || s.selected.is_none() {
        return Err(format!(
            "View > Command Palette opened without a focused field and rows (focused {}, {} rows)",
            s.field_focused, s.rows
        ));
    }
    println!(
        "selftest: View > Command Palette opened the palette ({} rows, search field focused)",
        s.rows
    );
    // The same item closes it again (cmd-K toggles).
    perform(&*top(Category::View)?, "Command Palette")?;
    wait_palette(ws, cx, false, "View > Command Palette (toggle)").await?;

    // A real ⌘K, then Escape: closes, and focus is back on the sidebar.
    cmd_key(main, "k", 40);
    let s = wait_palette(ws, cx, true, "⌘K").await?;
    if !s.field_focused {
        return Err("⌘K opened the palette but the search field is not focused".into());
    }
    plain_key(main, "\u{1b}", 53);
    wait_palette(ws, cx, false, "Escape").await?;
    sleep(cx, 100).await;
    let region = ws
        .update_in(cx, |w, window, cx| w.focused_region(window, cx))
        .map_err(|e| e.to_string())?;
    if region != Some(Region::Sidebar) {
        return Err(format!(
            "Escape closed the palette but focus is on {region:?}, want the sidebar"
        ));
    }
    println!(
        "selftest: real ⌘K opened the palette, Escape closed it and focus returned to the sidebar"
    );

    // Typing "dark" then Return runs app.theme_dark.
    cmd_key(main, "k", 40);
    wait_palette(ws, cx, true, "⌘K (typing)").await?;
    for (ch, code) in [("d", 2), ("a", 0), ("r", 15), ("k", 40)] {
        plain_key(main, ch, code);
        sleep(cx, 40).await;
    }
    sleep(cx, 120).await;
    let s = palette_snap(ws, cx)?;
    if s.query != "dark" || s.selected.as_deref() != Some("app.theme_dark") {
        return Err(format!(
            "typing \"dark\": query {:?}, highlighted {:?}, want app.theme_dark",
            s.query, s.selected
        ));
    }
    let before = command_log(cx)?;
    plain_key(main, "\r", 36);
    wait_palette(ws, cx, false, "Return").await?;
    sleep(cx, 250).await;
    let after = command_log(cx)?;
    let pref = ws
        .read_with(cx, |w, _| w.theme_pref())
        .map_err(|e| e.to_string())?;
    if after.last.map(crate::commands::CommandId::as_str) != Some("app.theme_dark")
        || after.runs != before.runs + 1
        || pref != ThemePref::Dark
    {
        return Err(format!(
            "palette \"dark\" + Return: log {after:?}, theme {pref:?}, want app.theme_dark and Dark"
        ));
    }
    println!(
        "selftest: palette: typing \"dark\" and Return ran app.theme_dark and the theme is Dark"
    );
    ws.update_in(cx, |w, window, cx| w.set_theme_pref(first_pref, window, cx))
        .map_err(|e| e.to_string())?;
    sleep(cx, 150).await;

    // Help > Keyboard Shortcuts opens the palette too.
    let help = top(Category::Help)?;
    expect_enabled(&help, "Keyboard Shortcuts", true, "the main window is key")?;
    global_item(cx, &help, "Keyboard Shortcuts", "app.keyboard_shortcuts").await?;
    wait_palette(ws, cx, true, "Help > Keyboard Shortcuts").await?;
    plain_key(main, "\u{1b}", 53);
    wait_palette(ws, cx, false, "Escape (Help)").await?;
    println!("selftest: Help > Keyboard Shortcuts opened the palette; Escape closed it");
    Ok(())
}

/// App menu: About shows the standard panel, which File > Close Window closes; Settings and the
/// reaches its global listener (its window arrives with 2.34); the palette is checked by
/// [`palette_check`]; the system items are present and enabled but never performed.
async fn app_check(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let app = top(Category::App)?;
    for title in [
        "About cadApp",
        "Settings…",
        "Hide cadApp",
        "Hide Others",
        "Show All",
        "Quit cadApp",
    ] {
        expect_enabled(&app, title, true, "the main window is key")?;
    }
    for title in ["Minimize", "Zoom"] {
        expect_enabled(
            &*top(Category::Window)?,
            title,
            true,
            "the main window is key",
        )?;
    }
    expect_enabled(
        &*top(Category::File)?,
        "Close Window",
        true,
        "the main window is key",
    )?;
    global_item(cx, &app, "Settings…", "app.settings").await?;
    super::settings::settings_check(main, ws, cx).await?;
    palette_check(main, ws, cx).await?;

    global_item(cx, &app, "About cadApp", "app.about").await?;
    let mut panel = None;
    for _ in 0..30 {
        sleep(cx, 100).await;
        let number = key_window_number();
        if number.is_some_and(|n| n != main.number) {
            panel = number;
            break;
        }
    }
    if panel.is_none() {
        return Err("About cadApp did not show a panel".into());
    }
    // The About panel is key, so Close Window closes it and not the main window.
    perform(&*top(Category::File)?, "Close Window")?;
    sleep(cx, 300).await;
    rekey(main, cx).await?;
    if key_window_number() != Some(main.number) {
        return Err("File > Close Window did not close the About panel".into());
    }
    println!("selftest: About cadApp showed the panel; File > Close Window closed it");
    Ok(())
}

/// The no-text-field state of the Edit menu in the main window.
fn edit_without_text_field() -> Result<(), String> {
    let edit = top(Category::Edit)?;
    for title in ["Undo", "Redo", "Cut", "Paste", "Select All"] {
        expect_enabled(&edit, title, false, "no text field has focus")?;
    }
    // gpui-component's Root registers a window-wide Copy handler (it copies selected static
    // text), so Copy stays enabled; with nothing selected it does nothing.
    expect_enabled(&edit, "Copy", true, "Root's window-wide copy")?;
    Ok(())
}

/// An exact copy of the general pasteboard: every item with every type's data.
struct PasteboardSnapshot(Vec<Vec<(Retained<NSString>, Retained<objc2_foundation::NSData>)>>);

impl PasteboardSnapshot {
    fn take() -> Self {
        let pb = NSPasteboard::generalPasteboard();
        let items = pb.pasteboardItems().map_or_else(Vec::new, |items| {
            items
                .iter()
                .map(|item| {
                    item.types()
                        .iter()
                        .filter_map(|ty| item.dataForType(&ty).map(|data| (ty, data)))
                        .collect()
                })
                .collect()
        });
        Self(items)
    }

    /// Writes the snapshot back; returns (items, types) written.
    fn restore(&self) -> Result<(usize, usize), String> {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        if self.0.is_empty() {
            return Ok((0, 0));
        }
        let mut written = Vec::new();
        let mut types = 0;
        for entries in &self.0 {
            let item = NSPasteboardItem::new();
            for (ty, data) in entries {
                if !item.setData_forType(data, ty) {
                    return Err(format!("could not restore pasteboard type {ty}"));
                }
                types += 1;
            }
            written.push(ProtocolObject::<dyn NSPasteboardWriting>::from_retained(
                item,
            ));
        }
        if pb.writeObjects(&NSArray::from_retained_slice(&written)) {
            Ok((written.len(), types))
        } else {
            Err("the pasteboard refused the restored items".into())
        }
    }
}

pub async fn menu_check(
    main: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    rekey(main, cx).await?;
    focus(ws, cx, Region::Sidebar)?;
    sleep(cx, 100).await;
    dump(&*main_menu()?, "");
    structure_check()?;
    edit_without_text_field()?;
    theme_check(ws, cx).await?;
    view_check(main, ws, cx).await?;
    window_zoom_check(ws, cx).await?;
    app_check(main, ws, cx).await?;
    let saved = PasteboardSnapshot::take();
    let edit = edit_check(main, cx).await;
    match saved.restore() {
        Ok((items, types)) => {
            println!("selftest: pasteboard restored exactly ({items} items, {types} types)");
        }
        Err(e) => println!("selftest: pasteboard restore failed: {e}"),
    }
    edit?;
    edit_without_text_field()?;
    ws.update_in(cx, |w, window, cx| {
        window.focus(&gpui::Focusable::focus_handle(w, cx), cx);
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, 80).await;
    println!("selftest: native menu bar ok");
    Ok(())
}
