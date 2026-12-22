//! The command registry (ADR 0008, task 2.17).
//!
//! One static table ([`COMMANDS`]) describes every command: its stable [`CommandId`], title,
//! menu placement, default key binding, availability and kind. Menus (task 2.31), the palette
//! (task 2.30), toolbar tooltips (task 2.21) and context menus are all generated from it, and each
//! command dispatches through one GPUI action.
//!
//! - [`registry`]: the table, the GPUI action types and the retired IDs.
//! - [`keymap`]: `KeyBinding`s built from each `default_binding`.
//! - [`menu`]: the menu-bar model and its conversion to `gpui::Menu` (task 2.31).
//! - [`palette`]: the command palette's rows (task 2.30).
//! - [`native_items`]: the standard macOS items that aren't registry commands (Hide, Quit, ...).
//! - [`global`]: the `app.*` global listeners.
//! - [`surfaces`]: command references held by other surfaces (toolbar, context menus).
//!
//! `CommandId`s are public API (keymaps, AI mappings, tests); the GPUI action types and their
//! `cad::Name` strings are internal and never persisted or shown.

// Wired into the shell by tasks 2.18, 2.30 and 2.31.
#![cfg_attr(not(test), expect(dead_code, reason = "wired in 2.18 / 2.30 / 2.31"))]
#![cfg_attr(test, allow(dead_code, reason = "wired in 2.18 / 2.30 / 2.31"))]

pub mod context_menu;
pub mod global;
pub mod keymap;
pub mod menu;
pub mod native_items;
pub mod palette;
pub mod registry;
pub mod surfaces;

#[cfg(test)]
mod tests;

use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Mutex, OnceLock};

use cad_ui::widgets::Glyph;
use gpui::{Action, OsAction};

use crate::app_state::AppState;

pub use registry::COMMANDS;

/// A stable, namespaced command identifier, for example `view.zoom_to_fit`. Public API: never
/// rename or reuse one (ADR 0008). Only the registry constructs one ([`CommandId::new`] is
/// crate-visible); everything else gets IDs from [`all`], [`get`] or [`resolve`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(&'static str);

impl CommandId {
    /// Wraps an ID string. Registry use only.
    pub(crate) const fn new(id: &'static str) -> Self {
        Self(id)
    }

    /// The ID as a string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The namespace (the first segment).
    #[must_use]
    pub fn namespace(self) -> &'static str {
        self.0.split('.').next().unwrap_or("")
    }
}

impl fmt::Debug for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// The fixed namespace list. Adding a namespace means amending ADR 0008.
pub const NAMESPACES: &[&str] = &[
    "app", "file", "edit", "view", "window", "help", "sketch", "feature", "export", "ai",
];

/// Menu placement and palette grouping.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Category {
    /// The application menu (cadApp).
    App,
    /// The File menu.
    File,
    /// The Edit menu.
    Edit,
    /// The View menu.
    View,
    /// The Window menu.
    Window,
    /// The Help menu.
    Help,
    /// Not in the menu bar; palette only.
    None,
}

impl Category {
    /// Menu-bar categories, in menu order.
    pub const MENU_ORDER: [Self; 6] = [
        Self::App,
        Self::File,
        Self::Edit,
        Self::View,
        Self::Window,
        Self::Help,
    ];

    /// The menu title (the App menu's title is replaced by the app name on macOS).
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::App => crate::identity::APP_NAME,
            Self::File => "File",
            Self::Edit => "Edit",
            Self::View => "View",
            Self::Window => "Window",
            Self::Help => "Help",
            Self::None => "",
        }
    }
}

/// The key context a default binding applies in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeyContext {
    /// No key context: the binding works in every window, including Settings. Every `app.*`
    /// command uses this. (ADR 0008 writes this as "none (global)".)
    Global,
    /// The main window's workspace root.
    Workspace,
    /// The viewport host (focus handle with `.key_context("Viewport")`, task 2.18).
    Viewport,
    /// Sketch mode (Phase 4).
    Sketch,
    /// gpui-component's text-input context (`gpui-base` `input/base/state.rs`).
    Input,
}

impl KeyContext {
    /// The GPUI key-context predicate, or `None` for a global binding.
    #[must_use]
    pub const fn predicate(self) -> Option<&'static str> {
        match self {
            Self::Global => None,
            Self::Workspace => Some("Workspace"),
            Self::Viewport => Some("Viewport"),
            Self::Sketch => Some("Sketch"),
            Self::Input => Some("Input"),
        }
    }
}

/// Who installs a default binding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BindingSource {
    /// The registry binds it with `App::bind_keys`.
    Registry,
    /// gpui-base's text input already binds it in the `Input` context; the registry records it
    /// for documentation, menus and the palette but does not bind it again.
    ProvidedByInput,
}

/// A default key binding: GPUI keystroke syntax plus the context it applies in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Binding {
    /// GPUI keystroke syntax, for example `"cmd-k"`.
    pub keys: &'static str,
    /// The key context.
    pub context: KeyContext,
    /// Who installs it.
    pub source: BindingSource,
}

/// Whether a command can run now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Availability {
    /// Runs; its handler is registered.
    Enabled,
    /// Shown greyed out with the reason; its handler is not registered.
    Disabled(&'static str),
    /// Left out of menus and the palette.
    Hidden,
}

/// The reason shown for commands that arrive in a later phase.
pub const LATER_VERSION: &str = "Available in a later version";

/// The reason shown for the text-editing commands while no text field has focus.
pub const NEEDS_TEXT_FIELD: &str = "Select a text field first";

/// How a command runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CommandKind {
    /// Changes app or view state only. Never an undo step.
    Ui,
    /// Builds a `cad_doc::Operation` applied through `Document::apply` (Phase 5). Disabled in
    /// Phase 2.
    Doc,
}

/// One row of the registry.
pub struct CommandSpec {
    /// Stable ID (public API).
    pub id: CommandId,
    /// Old IDs that resolve to this command.
    pub aliases: &'static [&'static str],
    /// Menu, palette and tooltip text; also the accessibility name. Sentence case.
    pub title: &'static str,
    /// Menu placement and palette grouping.
    pub category: Category,
    /// Optional submenu inside the category (for example `"Appearance"` under View).
    pub submenu: Option<&'static str>,
    /// Extra palette search terms.
    pub keywords: &'static [&'static str],
    /// The default key binding, if any.
    pub default_binding: Option<Binding>,
    /// The native Edit-menu action, if any.
    pub os_action: Option<OsAction>,
    /// Toolbar, palette and menu icon.
    pub icon: Option<Glyph>,
    /// Whether the command can run for this window's state.
    pub availability: fn(&AppState) -> Availability,
    /// How it runs.
    pub kind: CommandKind,
    /// Builds the GPUI action that dispatches this command.
    pub action: fn() -> Box<dyn Action>,
}

impl CommandSpec {
    /// The `TypeId` of this command's GPUI action.
    #[must_use]
    pub fn action_type(&self) -> TypeId {
        let action = (self.action)();
        action.as_ref().as_any().type_id()
    }

    /// Whether this command's handler is an app-global listener (every `app.*` command).
    #[must_use]
    pub fn is_global(&self) -> bool {
        self.id.namespace() == "app"
    }
}

impl fmt::Debug for CommandSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandSpec")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("category", &self.category)
            .field("default_binding", &self.default_binding)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Every registered command, in table order.
#[must_use]
pub fn all() -> &'static [CommandSpec] {
    COMMANDS
}

/// The command with exactly this ID (aliases are not followed).
#[must_use]
pub fn get(id: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|c| c.id.0 == id)
}

/// How a reference resolved.
#[derive(Clone, Copy, Debug)]
pub enum Resolved {
    /// A live ID.
    Id(&'static CommandSpec),
    /// An old ID listed in a command's `aliases`.
    Alias(&'static CommandSpec),
}

impl Resolved {
    /// The command, however it was found.
    #[must_use]
    pub fn spec(self) -> &'static CommandSpec {
        match self {
            Self::Id(c) | Self::Alias(c) => c,
        }
    }
}

/// Looks up a command by ID or alias. A lookup through an alias logs once per alias.
#[must_use]
pub fn resolve(id: &str) -> Option<Resolved> {
    if let Some(c) = get(id) {
        return Some(Resolved::Id(c));
    }
    let c = COMMANDS.iter().find(|c| c.aliases.contains(&id))?;
    warn_alias_once(id, c.id);
    Some(Resolved::Alias(c))
}

fn warn_alias_once(alias: &str, id: CommandId) {
    static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let first = WARNED
        .get_or_init(Mutex::default)
        .lock()
        .is_ok_and(|mut set| set.insert(alias.to_owned()));
    if first {
        eprintln!("command alias `{alias}` resolved to `{id}`; update the reference");
    }
}

/// The command a GPUI action dispatches, by the action's concrete type.
#[must_use]
pub fn for_action(action: &dyn Action) -> Option<&'static CommandSpec> {
    for_type(action.as_any().type_id())
}

/// The command whose GPUI action has this `TypeId`. The index is built once (one boxed action per
/// command), so lookups don't allocate.
#[must_use]
pub fn for_type(ty: TypeId) -> Option<&'static CommandSpec> {
    static INDEX: OnceLock<HashMap<TypeId, usize>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        COMMANDS
            .iter()
            .enumerate()
            .map(|(i, c)| (c.action_type(), i))
            .collect()
    });
    index.get(&ty).and_then(|&i| COMMANDS.get(i))
}

/// Marks that [`install`] has run in this app.
struct Installed;

impl gpui::Global for Installed {}

/// Binds every registry-sourced default key binding and registers the `app.*` global listeners.
/// Call once at start, after `cad_ui::widgets::init`. Invalid bindings are skipped and returned.
/// Installing twice is a bug (duplicate bindings and listeners): debug builds assert, release
/// builds ignore the second call.
pub fn install(cx: &mut gpui::App, sink: &global::CommandSink) -> Vec<keymap::BindingError> {
    if cx.has_global::<Installed>() {
        debug_assert!(false, "commands::install called twice");
        return Vec::new();
    }
    cx.set_global(Installed);
    let (bindings, errors) = keymap::key_bindings(cx);
    // gpui-component binds `cmd-alt-i` with no key context (its developer inspector). GPUI ranks
    // a context-free binding above a context-bound one for the same keys, so it would swallow
    // `view.toggle_inspector`. Unbind it; the registry's binding then wins.
    cx.bind_keys([gpui::KeyBinding::new(
        "cmd-alt-i",
        gpui::Unbind("inspector::ToggleInspector".into()),
        None,
    )]);
    cx.bind_keys(bindings);
    global::register(cx, sink);
    for e in &errors {
        eprintln!("{e}");
    }
    errors
}

/// Marks that [`install_native_items`] has run in this app.
struct NativeInstalled;

impl gpui::Global for NativeInstalled {}

/// Binds the native menu items' standard shortcuts (⌘H, ⌥⌘H, ⌘Q, ⌘W, ⌘M; no key context) and
/// registers their global listeners. Call once at start, after [`install`]. Invalid bindings are
/// skipped and returned. A second call is ignored (and asserts in debug builds).
pub fn install_native_items(
    cx: &mut gpui::App,
    ops: &native_items::WindowOps,
) -> Vec<keymap::BindingError> {
    if cx.has_global::<NativeInstalled>() {
        debug_assert!(false, "commands::install_native_items called twice");
        return Vec::new();
    }
    cx.set_global(NativeInstalled);
    let (bindings, errors) = native_items::key_bindings(cx);
    cx.bind_keys(bindings);
    native_items::register(cx, ops);
    for e in &errors {
        eprintln!("{e}");
    }
    errors
}
