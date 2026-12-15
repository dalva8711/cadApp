//! The menu-bar model generated from the registry (ADR 0008 "Menu bar").
//!
//! This is the pure tree; task 2.31 turns it into `gpui::Menu`s for `App::set_menus` (adding the
//! native items GPUI and `AppKit` provide: Hide, Quit, Services, Minimize, Zoom).

use super::{COMMANDS, Category, CommandSpec};

/// One entry in a menu.
#[derive(Debug)]
pub enum MenuNode {
    /// A command item.
    Command(&'static CommandSpec),
    /// A submenu (for example View > Appearance).
    Submenu {
        /// The submenu title.
        title: &'static str,
        /// Its command items, in table order.
        items: Vec<&'static CommandSpec>,
    },
}

/// One top-level menu.
#[derive(Debug)]
pub struct MenuModel {
    /// Which menu.
    pub category: Category,
    /// Its entries, in table order; a submenu sits where its first command is.
    pub items: Vec<MenuNode>,
}

/// Builds the menu tree from the registry, in [`Category::MENU_ORDER`]. Commands for which
/// `visible` is false (availability `Hidden`) are left out; `Category::None` commands are never in
/// the menu bar. Every menu appears, even if empty (File and Help in Phase 2).
pub fn menu_tree(visible: impl Fn(&CommandSpec) -> bool) -> Vec<MenuModel> {
    Category::MENU_ORDER
        .iter()
        .map(|&category| {
            let mut items: Vec<MenuNode> = Vec::new();
            for spec in COMMANDS
                .iter()
                .filter(|c| c.category == category && visible(c))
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
            MenuModel { category, items }
        })
        .collect()
}

impl MenuModel {
    /// Every command in this menu, submenus included, in order.
    pub fn commands(&self) -> impl Iterator<Item = &'static CommandSpec> + '_ {
        self.items.iter().flat_map(|n| match n {
            MenuNode::Command(c) => std::slice::from_ref(c).iter().copied(),
            MenuNode::Submenu { items, .. } => items.iter().copied(),
        })
    }
}
