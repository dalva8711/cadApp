//! The standard macOS menu items that are not registry commands (ADR 0008: "Standard items GPUI
//! or `AppKit` provide stay native"; task 2.31).
//!
//! `App::set_menus` replaces the whole main menu, so nothing is native unless we add it: Hide,
//! Hide others, Show all and Quit (App menu), Close window (File menu), Minimize and Zoom (Window
//! menu). They have no [`CommandId`](super::CommandId): they are not public API, never appear in
//! the palette and are never an AI capability. Each is a GPUI action with a global listener, and
//! its standard shortcut is a context-free binding, because GPUI derives a menu item's key
//! equivalent from the keymap.

use std::fmt;
use std::rc::Rc;

use gpui::{Action, App, KeyBinding};

// Internal action names; never persisted or shown.
gpui::actions!(
    cad_native,
    [
        HideApp,
        HideOthers,
        ShowAll,
        Quit,
        CloseWindow,
        Minimize,
        Zoom
    ]
);

/// One standard macOS menu item.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NativeItem {
    /// Hide cadApp (⌘H).
    HideApp,
    /// Hide the other apps (⌥⌘H).
    HideOthers,
    /// Show all apps.
    ShowAll,
    /// Quit cadApp (⌘Q). Settings are flushed by the quit handler (ADR 0009).
    Quit,
    /// Close the key window (⌘W), through `AppKit`'s `performClose:` like the close button.
    CloseWindow,
    /// Minimize the key window (⌘M).
    Minimize,
    /// Zoom the key window.
    Zoom,
}

impl NativeItem {
    /// Every native item.
    pub const ALL: [Self; 7] = [
        Self::HideApp,
        Self::HideOthers,
        Self::ShowAll,
        Self::Quit,
        Self::CloseWindow,
        Self::Minimize,
        Self::Zoom,
    ];

    /// The menu title, in Title Case like every menu-bar item (design-system.md section 4).
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::HideApp => "Hide cadApp",
            Self::HideOthers => "Hide Others",
            Self::ShowAll => "Show All",
            Self::Quit => "Quit cadApp",
            Self::CloseWindow => "Close Window",
            Self::Minimize => "Minimize",
            Self::Zoom => "Zoom",
        }
    }

    /// The standard shortcut in GPUI keystroke syntax, bound with no key context.
    #[must_use]
    pub const fn keys(self) -> Option<&'static str> {
        match self {
            Self::HideApp => Some("cmd-h"),
            Self::HideOthers => Some("alt-cmd-h"),
            Self::Quit => Some("cmd-q"),
            Self::CloseWindow => Some("cmd-w"),
            Self::Minimize => Some("cmd-m"),
            Self::ShowAll | Self::Zoom => None,
        }
    }

    /// The GPUI action behind the item.
    #[must_use]
    pub fn action(self) -> Box<dyn Action> {
        match self {
            Self::HideApp => Box::new(HideApp),
            Self::HideOthers => Box::new(HideOthers),
            Self::ShowAll => Box::new(ShowAll),
            Self::Quit => Box::new(Quit),
            Self::CloseWindow => Box::new(CloseWindow),
            Self::Minimize => Box::new(Minimize),
            Self::Zoom => Box::new(Zoom),
        }
    }
}

impl fmt::Display for NativeItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.title())
    }
}

/// What the key-window items do. `cad-app` supplies `AppKit` calls (`native.rs`); tests supply a
/// recorder. Kept behind a trait object so this module makes no `AppKit` calls itself.
#[derive(Clone)]
pub struct WindowOps {
    /// `performClose:` on the key window.
    pub close: Rc<dyn Fn()>,
    /// `performMiniaturize:` on the key window.
    pub minimize: Rc<dyn Fn()>,
    /// `performZoom:` on the key window.
    pub zoom: Rc<dyn Fn()>,
}

/// The context-free key bindings for the native items that have a shortcut. Bindings that fail
/// to parse are skipped and returned (a test makes sure there are none).
pub fn key_bindings(cx: &App) -> (Vec<KeyBinding>, Vec<super::keymap::BindingError>) {
    let mut bindings = Vec::new();
    let mut errors = Vec::new();
    for item in NativeItem::ALL {
        let Some(keys) = item.keys() else { continue };
        match KeyBinding::load(keys, item.action(), None, false, None, cx) {
            Ok(b) => bindings.push(b),
            Err(e) => errors.push(super::keymap::BindingError {
                owner: item.title(),
                keys,
                reason: e.to_string(),
            }),
        }
    }
    (bindings, errors)
}

/// Registers the global listener for every native item. Hide, Hide others, Show all and Quit use
/// GPUI's app calls; the window items act on whatever window is key (including non-GPUI panels
/// such as About), as in other Mac apps.
///
/// The window operations run in a spawned task, outside the GPUI app borrow that action dispatch
/// holds: `performClose:` asks the window's delegate (GPUI's should-close handlers) and
/// `performZoom:` resizes it (GPUI's bounds callbacks), and those callbacks need to borrow the
/// app. Run inside the borrow they fail, so a should-close veto would be skipped.
pub fn register(cx: &mut App, ops: &WindowOps) {
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| cx.quit());
    outside_borrow::<CloseWindow>(cx, &ops.close);
    outside_borrow::<Minimize>(cx, &ops.minimize);
    outside_borrow::<Zoom>(cx, &ops.zoom);
}

fn outside_borrow<A: Action>(cx: &mut App, op: &Rc<dyn Fn()>) {
    let op = Rc::clone(op);
    cx.on_action(move |_: &A, cx| {
        let op = Rc::clone(&op);
        cx.spawn(async move |_| op()).detach();
    });
}
