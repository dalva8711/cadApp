//! The command palette's rows, generated from the registry (ADR 0008, task 2.30).
//!
//! [`items`] turns every command that isn't `Hidden` into a [`PaletteItem`]: the registry title,
//! keywords and icon, the live key binding (so a user's rebinding shows), and, for a `Disabled`
//! command, its reason. The palette command itself is left out (it is already open, and running
//! it would only close and reopen the palette) and `app.keyboard_shortcuts` (which opens the
//! palette, so a row for it would do nothing). Which command a row runs, and whether it still
//! can, is decided by the workspace when the row is chosen ([`CommandSpec::availability`] is
//! checked again then).

use cad_ui::palette::PaletteItem;
use cad_ui::widgets::shortcut_for_action;
use gpui::{App, SharedString};

use super::{Availability, COMMANDS, Category, CommandSpec};
use crate::app_state::AppState;

/// The commands the palette leaves out: it is already open, and Keyboard Shortcuts only opens it.
pub const LEFT_OUT: &[&str] = &["app.command_palette", "app.keyboard_shortcuts"];

/// The short category shown at a row's trailing edge: the submenu ("Appearance"), else the menu
/// the command lives in, else (palette-only commands) what it works on.
#[must_use]
pub fn group(spec: &CommandSpec) -> &'static str {
    if let Some(submenu) = spec.submenu {
        return submenu;
    }
    match spec.category {
        Category::App => "App",
        Category::None => match spec.id.namespace() {
            "export" => "Export",
            _ => "Model",
        },
        other => other.title(),
    }
}

/// One palette row for `spec`, or `None` if it is hidden or is the palette itself.
#[must_use]
pub fn item(spec: &'static CommandSpec, state: &AppState, cx: &App) -> Option<PaletteItem> {
    if LEFT_OUT.contains(&spec.id.as_str()) {
        return None;
    }
    let unavailable = match (spec.availability)(state) {
        Availability::Hidden => return None,
        Availability::Enabled => None,
        Availability::Disabled(reason) => Some(SharedString::new_static(reason)),
    };
    let action = (spec.action)();
    let shortcut = shortcut_for_action(action.as_ref(), cx);
    // The shortcut text finds the command too: typing "⌘K" or "⌘0" lists what it runs.
    let keywords = spec
        .keywords
        .iter()
        .map(|k| SharedString::new_static(k))
        .chain(shortcut.clone())
        .collect();
    Some(PaletteItem {
        id: SharedString::new_static(spec.id.as_str()),
        title: SharedString::new_static(spec.title),
        keywords,
        group: SharedString::new_static(group(spec)),
        glyph: spec.icon,
        shortcut,
        unavailable,
    })
}

/// Where a command sits in the list with an empty query: what a beginner reaches for first
/// (the panels and Zoom to fit), then Appearance, Window, Edit, App, and the modeling commands
/// that aren't built yet last. A stand-in for "recent commands first" until there is a command
/// history (design-system.md 10.11). Ties keep registry order.
fn usefulness(spec: &CommandSpec) -> u8 {
    match (spec.submenu, spec.category) {
        (Some(_), _) => 1,
        (None, Category::View) => 0,
        (None, Category::Window) => 2,
        (None, Category::Edit) => 3,
        (None, Category::Help) => 4,
        (None, Category::App) => 5,
        (None, Category::File | Category::None) => 6,
    }
}

/// Every palette row, in the order of an empty query ([`usefulness`], then registry order).
#[must_use]
pub fn items(state: &AppState, cx: &App) -> Vec<PaletteItem> {
    let mut specs: Vec<&'static CommandSpec> = COMMANDS.iter().collect();
    specs.sort_by_key(|spec| usefulness(spec));
    specs
        .into_iter()
        .filter_map(|spec| item(spec, state, cx))
        .collect()
}
