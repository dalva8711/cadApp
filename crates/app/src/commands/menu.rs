//! The menu bar, generated from the registry (ADR 0008 "Menu bar", task 2.31).
//!
//! [`menu_tree`] is the pure model: every registry command with a menu [`Category`], the native
//! items ([`NativeItem`]: Hide, Quit, Close window, Minimize, Zoom), the Services submenu and the
//! separators, in menu order. [`gpui_menus`] turns it into the `gpui::Menu`s `App::set_menus`
//! takes. The model has no GPUI state, so the invariant tests check it without a window.
//!
//! Enabled state is not set here: `AppKit` validates every item when a menu opens, and GPUI
//! answers with `App::is_action_available` (a handler on the focused dispatch path, or a global
//! listener). Titles and check marks are fixed when the menus are built, so the shell rebuilds
//! the bar whenever one of its inputs changes: the theme (check mark), panel visibility (Show/Hide
//! titles), or a command's `Hidden` state (whether it is in the tree at all).
//!
//! Menu titles are Title Case (HIG); everything else, including the palette, stays sentence case.

use cad_ui::shell::Panel;
use gpui::{Action, Keymap, Menu, MenuItem, SystemMenuType};

use super::native_items::NativeItem;
use super::{COMMANDS, Category, CommandId, CommandSpec};

/// One entry in a menu.
#[derive(Debug)]
pub enum MenuNode {
    /// A registry command item.
    Command(&'static CommandSpec),
    /// A submenu of registry commands (for example View > Appearance).
    Submenu {
        /// The submenu title.
        title: &'static str,
        /// Its command items, in table order.
        items: Vec<&'static CommandSpec>,
    },
    /// A standard macOS item that is not a registry command.
    Native(NativeItem),
    /// The system Services submenu (App menu).
    Services,
    /// A separator line.
    Separator,
}

/// One top-level menu.
#[derive(Debug)]
pub struct MenuModel {
    /// Which menu.
    pub category: Category,
    /// Its entries, in order.
    pub items: Vec<MenuNode>,
}

/// The title of the system Services submenu.
pub const SERVICES_TITLE: &str = "Services";

/// Which group of its menu a command sits in; groups are separated by a line. About is alone at
/// the top of the App menu, Undo and Redo above the clipboard items, the command palette alone at
/// the top of View, and submenus (Appearance) at the bottom of their menu.
fn group(spec: &CommandSpec) -> u8 {
    use gpui::OsAction::{Redo, Undo};
    if spec.submenu.is_some() {
        return 2;
    }
    match spec.category {
        Category::App => u8::from(spec.id.as_str() != "app.about"),
        Category::Edit => u8::from(!matches!(spec.os_action, Some(Undo | Redo))),
        Category::View => u8::from(spec.id.as_str() != "app.command_palette"),
        _ => 0,
    }
}

/// The command entries of one group: plain items in table order, and each submenu where its first
/// command is.
fn command_nodes(
    category: Category,
    group_index: u8,
    visible: &impl Fn(&CommandSpec) -> bool,
) -> Vec<MenuNode> {
    let mut items: Vec<MenuNode> = Vec::new();
    for spec in COMMANDS
        .iter()
        .filter(|c| c.category == category && group(c) == group_index && visible(c))
    {
        match spec.submenu {
            None => items.push(MenuNode::Command(spec)),
            Some(title) => {
                let existing = items.iter_mut().find_map(|n| match n {
                    MenuNode::Submenu { title: t, items } if *t == title => Some(items),
                    _ => None,
                });
                match existing {
                    Some(sub) => sub.push(spec),
                    None => items.push(MenuNode::Submenu {
                        title,
                        items: vec![spec],
                    }),
                }
            }
        }
    }
    items
}

/// Builds the menu tree, in [`Category::MENU_ORDER`]. Commands for which `visible` is false
/// (availability `Hidden`) are left out; `Category::None` commands are never in the menu bar.
/// Every menu appears; Help holds Keyboard Shortcuts (macOS adds its search field).
pub fn menu_tree(visible: impl Fn(&CommandSpec) -> bool) -> Vec<MenuModel> {
    use NativeItem::{CloseWindow, HideApp, HideOthers, Minimize, Quit, ShowAll, Zoom};
    let natives = |items: &[NativeItem]| items.iter().map(|&n| MenuNode::Native(n)).collect();
    Category::MENU_ORDER
        .iter()
        .map(|&category| {
            let [first, second, third] = [0, 1, 2].map(|g| command_nodes(category, g, &visible));
            let groups: Vec<Vec<MenuNode>> = match category {
                Category::App => vec![
                    first,
                    second,
                    third,
                    vec![MenuNode::Services],
                    natives(&[HideApp, HideOthers, ShowAll]),
                    natives(&[Quit]),
                ],
                Category::File => vec![first, second, third, natives(&[CloseWindow])],
                Category::Window => vec![natives(&[Minimize, Zoom]), first, second, third],
                Category::Edit | Category::View | Category::Help | Category::None => {
                    vec![first, second, third]
                }
            };
            let mut items = Vec::new();
            for g in groups.into_iter().filter(|g| !g.is_empty()) {
                if !items.is_empty() {
                    items.push(MenuNode::Separator);
                }
                items.extend(g);
            }
            MenuModel { category, items }
        })
        .collect()
}

impl MenuModel {
    /// Every registry command in this menu, submenus included, in order.
    pub fn commands(&self) -> impl Iterator<Item = &'static CommandSpec> + '_ {
        self.items.iter().flat_map(|n| match n {
            MenuNode::Command(c) => std::slice::from_ref(c).iter().copied(),
            MenuNode::Submenu { items, .. } => items.iter().copied(),
            MenuNode::Native(_) | MenuNode::Services | MenuNode::Separator => [].iter().copied(),
        })
    }

    /// Every native item in this menu, in order.
    pub fn natives(&self) -> impl Iterator<Item = NativeItem> + '_ {
        self.items.iter().filter_map(|n| match n {
            MenuNode::Native(item) => Some(*item),
            _ => None,
        })
    }
}

/// Words the HIG leaves lowercase in Title Case unless they come first or last: articles,
/// coordinating conjunctions and prepositions of up to four letters.
const SMALL_WORDS: &[&str] = &[
    "a", "an", "the", "and", "but", "or", "nor", "for", "so", "yet", "as", "at", "by", "in", "of",
    "off", "on", "out", "per", "to", "up", "via", "from", "into", "onto", "with",
];

/// Title Case for menu-bar items (HIG; design-system.md section 4 makes the menu bar the one
/// exception to sentence case). Only plain lowercase words change, so names like `cadApp` and
/// `3MF` keep their spelling; small words stay lowercase unless first or last.
#[must_use]
pub fn title_case(title: &str) -> String {
    let words: Vec<&str> = title.split(' ').collect();
    let last = words.len().saturating_sub(1);
    words
        .iter()
        .enumerate()
        .map(|(i, word)| {
            let plain = word.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && !word.chars().any(|c| c.is_ascii_uppercase());
            let bare = word.trim_end_matches(|c: char| !c.is_alphanumeric());
            if !plain || (i != 0 && i != last && SMALL_WORDS.contains(&bare)) {
                return (*word).to_owned();
            }
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The menu title of a panel toggle, which says what choosing it does now ("Hide Sidebar" while
/// the sidebar is shown, as in other Mac apps). `None` for every other command. The palette keeps
/// the registry title ("Toggle sidebar").
#[must_use]
pub fn toggle_title(id: CommandId, shown: bool) -> Option<&'static str> {
    Some(match (id.as_str(), shown) {
        ("view.toggle_sidebar", true) => "Hide Sidebar",
        ("view.toggle_sidebar", false) => "Show Sidebar",
        ("view.toggle_inspector", true) => "Hide Inspector",
        ("view.toggle_inspector", false) => "Show Inspector",
        ("view.toggle_timeline", true) => "Hide Timeline",
        ("view.toggle_timeline", false) => "Show Timeline",
        _ => return None,
    })
}

/// The panel a Show/Hide command toggles.
#[must_use]
pub fn toggled_panel(id: CommandId) -> Option<Panel> {
    Some(match id.as_str() {
        "view.toggle_sidebar" => Panel::Sidebar,
        "view.toggle_inspector" => Panel::Inspector,
        "view.toggle_timeline" => Panel::Timeline,
        _ => return None,
    })
}

/// A command's menu-bar title: its show/hide title when it is a panel toggle and `shown` is known,
/// otherwise its registry title in Title Case.
#[must_use]
pub fn menu_title(spec: &CommandSpec, shown: Option<bool>) -> String {
    shown
        .and_then(|s| toggle_title(spec.id, s))
        .map_or_else(|| title_case(spec.title), str::to_owned)
}

fn action_item(name: String, action: Box<dyn Action>, spec: Option<&CommandSpec>) -> MenuItem {
    MenuItem::Action {
        name: name.into(),
        action,
        os_action: spec.and_then(|s| s.os_action),
        checked: false,
        disabled: false,
    }
}

/// Converts the tree into `gpui::Menu`s for `App::set_menus`. `checked` puts a check mark on a
/// command (the current theme); `shown` says whether a panel toggle's panel is on screen (for
/// its Show/Hide title). Items are never built disabled: `AppKit` validates them when the menu
/// opens.
pub fn gpui_menus(
    tree: &[MenuModel],
    checked: impl Fn(CommandId) -> bool,
    shown: impl Fn(CommandId) -> Option<bool>,
) -> Vec<Menu> {
    let command = |spec: &'static CommandSpec| {
        action_item(
            menu_title(spec, shown(spec.id)),
            (spec.action)(),
            Some(spec),
        )
        .checked(checked(spec.id))
    };
    tree.iter()
        .map(|m| {
            Menu::new(m.category.title()).items(m.items.iter().map(|node| match node {
                MenuNode::Command(spec) => command(spec),
                MenuNode::Submenu { title, items } => MenuItem::submenu(
                    Menu::new(title_case(title)).items(items.iter().map(|s| command(s))),
                ),
                MenuNode::Native(item) => action_item(item.title().to_owned(), item.action(), None),
                MenuNode::Services => {
                    MenuItem::os_submenu(SERVICES_TITLE, SystemMenuType::Services)
                }
                MenuNode::Separator => MenuItem::separator(),
            }))
        })
        .collect()
}

/// The keystroke `AppKit` shows (and matches) as a menu item's key equivalent, derived the way
/// gpui-pre-macos 0.3.16 does it (`platform.rs`, `create_menu_item`): the earliest binding for
/// the action whose predicate matches a fixed `Workspace > Pane > Editor` context, or else the
/// first binding. Only single-keystroke bindings become key equivalents. Tests use this to
/// check every item's key equivalent against the registry.
pub fn key_equivalent(keymap: &Keymap, action: &dyn Action) -> Option<gpui::KeybindingKeystroke> {
    let default_context = {
        let mut workspace = gpui::KeyContext::new_with_defaults(gpui::OperatingSystem::Mac);
        workspace.add("Workspace");
        let mut pane = gpui::KeyContext::new_with_defaults(gpui::OperatingSystem::Mac);
        pane.add("Pane");
        let mut editor = gpui::KeyContext::new_with_defaults(gpui::OperatingSystem::Mac);
        editor.add("Editor");
        pane.extend(&editor);
        workspace.extend(&pane);
        [workspace]
    };
    let bindings: Vec<_> = keymap.bindings_for_action(action).collect();
    let chosen = bindings
        .iter()
        .find(|b| b.predicate().is_none_or(|p| p.eval(&default_context)))
        .or_else(|| bindings.first())?;
    match chosen.keystrokes() {
        [one] => Some(one.clone()),
        _ => None,
    }
}
