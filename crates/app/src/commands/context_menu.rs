//! The sidebar rows' context menus (ADR 0008, task 2.28): which commands each kind of row offers.
//!
//! A menu names commands by ID only. Titles, shortcuts and whether a command can run come from
//! the registry, so a context menu can't disagree with the menu bar or the palette.

use cad_ui::menu::{MenuEntry, MenuItem};
use cad_ui::model::ItemIcon;
use cad_ui::widgets::shortcut_for_action;
use gpui::{App, SharedString};

use super::Availability;
use crate::app_state::AppState;

/// Command groups, separated by hairlines in the menu.
type Groups = &'static [&'static [&'static str]];

/// The commands for a row of this kind: what can be made from it first, then the view.
#[must_use]
pub fn groups(icon: ItemIcon) -> Groups {
    const VIEW: &[&str] = &["view.zoom_to_fit", "view.toggle_inspector"];
    match icon {
        ItemIcon::Sketch => &[&["feature.extrude", "feature.revolve"], VIEW],
        ItemIcon::Body => &[&["feature.fillet"], &["export.stl", "export.3mf"], VIEW],
        ItemIcon::Plane | ItemIcon::Origin => &[&["sketch.new"], VIEW],
        _ => &[VIEW],
    }
}

/// The menu for a row of this kind. Hidden commands are left out, and so is a group with none
/// left.
#[must_use]
pub fn entries(icon: ItemIcon, state: &AppState, cx: &App) -> Vec<MenuEntry> {
    let mut out = Vec::new();
    for group in groups(icon) {
        let items: Vec<MenuEntry> = group
            .iter()
            .filter_map(|id| item(id, state, cx))
            .map(MenuEntry::Item)
            .collect();
        if !items.is_empty() && !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        out.extend(items);
    }
    out
}

fn item(id: &str, state: &AppState, cx: &App) -> Option<MenuItem> {
    let spec = super::get(id)?;
    let unavailable = match (spec.availability)(state) {
        Availability::Hidden => return None,
        Availability::Enabled => None,
        Availability::Disabled(reason) => Some(SharedString::new_static(reason)),
    };
    Some(MenuItem {
        id: SharedString::new_static(spec.id.as_str()),
        title: SharedString::new_static(spec.title),
        shortcut: shortcut_for_action((spec.action)().as_ref(), cx),
        unavailable,
    })
}
