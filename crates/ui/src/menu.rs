//! The context menu (design-system.md section 10.9; task 2.28): a list of commands at a point.
//!
//! Like the command palette it knows nothing about the command registry: the owner hands it
//! [`MenuEntry`]s and gets a [`MenuEvent`] back, renders it as the last child of the window's
//! content, and drops it on either event. The owner restores focus.
//!
//! gpui-component's `menu` is not used: it draws with its own theme keys and has no way to say
//! why an item is dimmed.
//!
//! - **Keys:** Up and Down move over the items that can run and wrap, Home and End jump, Return
//!   and Space run, Escape closes, and typing jumps to the next title that starts with the text.
//!   Tab does nothing, so focus can't leave.
//! - **Mouse:** moving over an item highlights it and a click runs it. A press anywhere else
//!   closes the menu and does nothing more. A click on a dimmed item does nothing.
//! - **Accessibility:** a named `Menu` of `MenuItem`s, the highlighted one as the active
//!   descendant. An item's description is its shortcut, or why it can't run.

use std::time::{Duration, Instant};

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyBinding, KeyDownEvent, ParentElement, Pixels, Point, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, anchored, div,
    prelude::FluentBuilder as _, px,
};

use crate::palette::{Step, first_enabled, step};
use crate::popover;
use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;

gpui::actions!(
    cad_menu,
    [
        /// Tab or Shift-Tab pressed in a menu: does nothing, so focus stays.
        SwallowTab
    ]
);

/// The key context of the menu panel.
const CONTEXT: &str = "ContextMenu";

/// Keeps Tab in the menu (see `palette::bind_keys` for why it takes a binding).
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", SwallowTab, Some(CONTEXT)),
        KeyBinding::new("shift-tab", SwallowTab, Some(CONTEXT)),
    ]);
}

/// Height of an item.
pub const ITEM_HEIGHT: f32 = tokens::SIZE_CONTROL_REGULAR;
/// A menu is at least this wide.
pub const MIN_WIDTH: f32 = 200.0;
/// A menu is at most this wide; longer titles are cut with an ellipsis.
pub const MAX_WIDTH: f32 = 320.0;
/// Typed letters farther apart than this start a new search.
const TYPE_AHEAD: Duration = Duration::from_millis(1000);

/// One command in a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    /// Stable identifier, handed back in [`MenuEvent::Run`].
    pub id: SharedString,
    /// The item's text and accessible name.
    pub title: SharedString,
    /// The shortcut, already formatted ("⌘0").
    pub shortcut: Option<SharedString>,
    /// Why the command can't run now (the item is dimmed).
    pub unavailable: Option<SharedString>,
}

/// A line of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    /// A command.
    Item(MenuItem),
    /// A hairline between groups.
    Separator,
}

impl MenuEntry {
    /// The item, unless this is a separator.
    #[must_use]
    pub fn item(&self) -> Option<&MenuItem> {
        match self {
            Self::Item(item) => Some(item),
            Self::Separator => None,
        }
    }

    fn enabled(&self) -> bool {
        self.item().is_some_and(|i| i.unavailable.is_none())
    }
}

/// What a menu tells its owner. Either way the menu is done: drop it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MenuEvent {
    /// The user chose the command with this ID.
    Run(SharedString),
    /// The user closed it without choosing.
    Dismiss,
}

/// The entry typing `text` jumps to: the first that can run and whose title starts with it,
/// ignoring case. Pure.
#[must_use]
pub fn type_ahead(entries: &[MenuEntry], text: &str) -> Option<usize> {
    let text = text.to_lowercase();
    if text.is_empty() {
        return None;
    }
    entries.iter().position(|e| {
        e.enabled()
            && e.item()
                .is_some_and(|i| i.title.to_lowercase().starts_with(&text))
    })
}

/// An open context menu.
pub struct ContextMenu {
    label: SharedString,
    entries: Vec<MenuEntry>,
    position: Point<Pixels>,
    colors: Colors,
    focus: FocusHandle,
    selected: Option<usize>,
    typed: String,
    typed_at: Option<Instant>,
    done: bool,
    _activation: Subscription,
}

impl EventEmitter<MenuEvent> for ContextMenu {}

impl ContextMenu {
    /// Opens a menu named `label` with its corner at `position` (window coordinates) and focuses
    /// it. Opened from the keyboard, its first item is highlighted; from the mouse, none is.
    pub fn new(
        label: impl Into<SharedString>,
        entries: Vec<MenuEntry>,
        position: Point<Pixels>,
        from_keyboard: bool,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Menus close when the user goes to another window or app.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.dismiss(cx);
            }
        });
        let mut this = Self {
            label: label.into(),
            entries,
            position,
            colors,
            focus,
            selected: None,
            typed: String::new(),
            typed_at: None,
            done: false,
            _activation: activation,
        };
        if from_keyboard {
            this.selected = first_enabled(&this.flags());
        }
        this
    }

    fn flags(&self) -> Vec<bool> {
        self.entries.iter().map(MenuEntry::enabled).collect()
    }

    /// The highlighted command's ID.
    #[must_use]
    pub fn selected_id(&self) -> Option<&str> {
        let item = self.entries.get(self.selected?)?.item()?;
        Some(item.id.as_ref())
    }

    /// The entries (tests and SELFTEST read them).
    #[must_use]
    pub fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    /// Switches the semantic colors (a theme change while it is open).
    pub fn set_colors(&mut self, colors: Colors, cx: &mut Context<Self>) {
        self.colors = colors;
        cx.notify();
    }

    /// Closes the menu without choosing.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.finish(MenuEvent::Dismiss, cx);
    }

    fn finish(&mut self, event: MenuEvent, cx: &mut Context<Self>) {
        if !self.done {
            self.done = true;
            cx.emit(event);
        }
    }

    fn select(&mut self, to: Option<usize>, cx: &mut Context<Self>) {
        if to.is_some() && to != self.selected {
            self.selected = to;
            cx.notify();
        }
    }

    fn run(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let entry = index.and_then(|i| self.entries.get(i));
        if let Some(item) = entry.filter(|e| e.enabled()).and_then(MenuEntry::item) {
            let id = item.id.clone();
            self.finish(MenuEvent::Run(id), cx);
        }
    }

    fn type_text(&mut self, text: &str, now: Instant, cx: &mut Context<Self>) {
        let fresh = self
            .typed_at
            .is_none_or(|at| now.duration_since(at) > TYPE_AHEAD);
        if fresh {
            self.typed.clear();
        }
        self.typed_at = Some(now);
        self.typed.push_str(text);
        self.select(type_ahead(&self.entries, &self.typed), cx);
    }

    fn typing(&self, now: Instant) -> bool {
        self.typed_at
            .is_some_and(|at| now.duration_since(at) <= TYPE_AHEAD)
    }

    /// Handles a key; every plain key is the menu's while it is open.
    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = event.keystroke.modifiers;
        if m.platform || m.control || m.alt {
            return false;
        }
        let now = Instant::now();
        let flags = self.flags();
        match event.keystroke.key.as_str() {
            "up" => self.select(step(&flags, self.selected, Step::Prev), cx),
            "down" => self.select(step(&flags, self.selected, Step::Next), cx),
            "home" => self.select(first_enabled(&flags), cx),
            "end" => self.select(flags.iter().rposition(|e| *e), cx),
            // Part of a title being typed ("zoom to"), else Space runs the item like Return.
            "space"
                if self.typing(now)
                    && type_ahead(&self.entries, &format!("{} ", self.typed)).is_some() =>
            {
                self.type_text(" ", now, cx);
            }
            "enter" | "space" => self.run(self.selected, cx),
            "escape" => self.dismiss(cx),
            _ => {
                if let Some(text) = &event.keystroke.key_char {
                    let text = text.clone();
                    self.type_text(&text, now, cx);
                }
            }
        }
        true
    }

    fn item_row(
        &self,
        index: usize,
        item: &MenuItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = self.colors;
        let enabled = item.unavailable.is_none();
        let selected = self.selected == Some(index);
        let description = match (&item.unavailable, &item.shortcut) {
            (Some(reason), _) => Some(SharedString::from(format!("Unavailable. {reason}"))),
            (None, keys) => keys.clone(),
        };
        div()
            .debug_selector(move || format!("menu-item-{index}"))
            .id(("menu-item", index))
            .role(Role::MenuItem)
            .aria_label(item.title.clone())
            .when_some(description, StatefulInteractiveElement::aria_description)
            .when(selected, StatefulInteractiveElement::aria_active_descendant)
            .flex_none()
            .h(px(ITEM_HEIGHT))
            .px(px(tokens::SPACE_2))
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_4))
            .rounded(px(tokens::RADIUS_CONTROL))
            .type_step(tokens::TYPE_BODY)
            .text_color(if enabled {
                c.text_primary
            } else {
                c.text_disabled
            })
            .when(selected, |d| d.bg(c.accent_subtle))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.entries.get(index).is_some_and(MenuEntry::enabled) {
                    this.select(Some(index), cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.run(Some(index), cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(item.title.clone()),
            )
            .when_some(item.shortcut.clone().filter(|_| enabled), |d, keys| {
                d.child(div().flex_none().text_color(c.text_secondary).child(keys))
            })
    }
}

impl Focusable for ContextMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let hairline = px(1.0 / window.scale_factor().max(1.0));
        let rows: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, entry)| match entry {
                MenuEntry::Item(item) => self.item_row(i, item, cx).into_any_element(),
                MenuEntry::Separator => div()
                    .flex_none()
                    .h(hairline)
                    .mx(px(tokens::SPACE_2))
                    .my(px(tokens::SPACE_1))
                    .bg(c.border_hairline)
                    .into_any_element(),
            })
            .collect();
        let weak = cx.weak_entity();
        let panel = popover::surface(&c, window)
            .id("context-menu")
            .debug_selector(|| "context-menu".to_owned())
            .key_context(CONTEXT)
            .on_action(|_: &SwallowTab, _, _| {})
            .role(Role::Menu)
            .aria_label(self.label.clone())
            .track_focus(&self.focus)
            .min_w(px(MIN_WIDTH))
            .max_w(px(MAX_WIDTH))
            .p(px(tokens::SPACE_1))
            // A press on the panel (a dimmed item, the padding) doesn't reach the backdrop, and
            // doesn't take focus from the menu.
            .on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .capture_key_down(cx.listener(|this, event, _, cx| {
                if this.key(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(rows);
        popover::backdrop("context-menu-backdrop", move |_, cx| {
            let _ = weak.update(cx, ContextMenu::dismiss);
        })
        .child(
            anchored()
                .position(self.position)
                .snap_to_window_with_margin(px(popover::WINDOW_MARGIN))
                .child(popover::appear("context-menu-in", panel, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &'static str, unavailable: bool) -> MenuEntry {
        MenuEntry::Item(MenuItem {
            id: title.into(),
            title: title.into(),
            shortcut: None,
            unavailable: unavailable.then(|| "Later".into()),
        })
    }

    #[test]
    fn typing_finds_the_first_title_that_can_run() {
        let entries = [
            item("Export STL…", true),
            MenuEntry::Separator,
            item("Extrude", false),
            item("Zoom to fit", false),
        ];
        assert_eq!(type_ahead(&entries, "e"), Some(2), "skips the dimmed one");
        assert_eq!(type_ahead(&entries, "ZOOM TO"), Some(3));
        assert_eq!(type_ahead(&entries, "x"), None);
        assert_eq!(type_ahead(&entries, ""), None);
        assert_eq!(type_ahead(&[], "a"), None);
    }
}
