//! The sidebar tree (design-system.md section 10.5; task 2.23): a section header and the visible
//! rows of a [`TreeModel`], with row states, mouse and keyboard selection, disclosure, and the
//! empty state.
//!
//! The component is stateless about the document (ADR 0007): it renders a [`TreeModel`] and emits
//! [`TreeEvent`]s. `cad-app` owns the selection and the expanded flags, applies the events, and
//! passes the next model.
//!
//! **Focus.** The tree is one Tab stop: the sidebar *region's* focus handle (the shell already
//! makes it a stop), not one handle per row. Arrow keys act while that region has focus, through
//! [`Tree::key_handler`], which the owner hands to the shell with `Shell::sidebar_keys`. The
//! cursor is the primary selected row ([`TreeModel::primary`]), as in a Finder list: arrows move
//! the selection. The primary row also carries `aria_active_descendant`, so assistive technology
//! follows it although focus stays on the region.
//!
//! **Accessibility.** `Role::Tree` with a name; every row a `TreeItem` with level, selected and
//! expanded state set natively (`aria_*`) and, because `accesskit_macos` exposes neither level
//! nor expanded (a11y-gaps.md), also in the label: `"Bodies, collapsed, level 1"`. A row's state
//! is never colour alone: a trailing glyph (warning triangle, sparkles, slashed eye) and the label
//! ("failed to build", "made by Claude", "suppressed") carry it too.
//!
//! **Context menu.** A right-button press on a row (or a control-click, which GPUI reports as
//! one) and Shift-F10 on the primary row call [`Tree::on_context_menu`]'s handler with the row and
//! where to open the menu; the owner shows it.
//!
//! **Not yet.** Rename and drag-reorder come with the document. The disclosure chevron swaps glyphs
//! instantly; animating it (spec section 7, `motion.base`) is owed and must take its duration from
//! [`crate::motion::MotionExt`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Pixels, Point, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, prelude::FluentBuilder as _,
    px,
};

use crate::debug_states::{VisualState, forced};
use crate::model::{NavKey, RowKey, RowState, SelectMode, TreeEvent, TreeModel, TreeRow};
use crate::shell::empty_state;
use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;
use crate::widgets::{self, Glyph};

/// Handler for [`TreeEvent`]s.
pub type TreeHandler = Rc<dyn Fn(TreeEvent, &mut Window, &mut App)>;

/// Asks the owner for a row's context menu: the row, where to open it (window coordinates), and
/// whether it was asked for from the keyboard.
pub type ContextMenuHandler = Rc<dyn Fn(RowKey, Point<Pixels>, bool, &mut Window, &mut App)>;

/// Handler for key presses while the tree's region has focus.
pub type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

/// Row height (`size.control.small`, section 10.5).
pub const ROW_HEIGHT: f32 = tokens::SIZE_CONTROL_SMALL;
/// Indent per nesting level.
pub const INDENT: f32 = tokens::SPACE_4;
/// Inset of a row's selection fill from the sidebar edges (section 10.5).
pub const ROW_INSET: f32 = tokens::SPACE_1;
/// Padding between a row's fill and its content.
pub const ROW_PAD: f32 = tokens::SPACE_2;
/// Width of the disclosure slot; leaves reserve it too, so icons line up.
pub const DISCLOSURE: f32 = tokens::ICON_SIZE;
/// Gap between the disclosure slot and the icon, and between the icon and the label.
pub const GAP: f32 = tokens::SPACE_1;

/// Distance from the sidebar's edge to the icon of a top-level row (and so to the section header
/// text, which aligns with it).
#[must_use]
pub const fn icon_left() -> f32 {
    ROW_INSET + ROW_PAD + DISCLOSURE + GAP
}

/// What the tree remembers between frames: its scroll position, and the primary row it last
/// scrolled into view (so a user's own scrolling isn't undone on every frame).
#[derive(Default)]
struct TreeView {
    scroll: ScrollHandle,
    scrolled_to: RefCell<Option<RowKey>>,
}

/// The sidebar tree. Build it in `render` and hand it to the shell as the sidebar content.
#[derive(IntoElement)]
pub struct Tree {
    colors: Colors,
    model: Rc<TreeModel>,
    focus: FocusHandle,
    on_event: TreeHandler,
    on_menu: Option<ContextMenuHandler>,
    /// Where the primary row was last painted (Shift-F10 opens its menu there).
    primary_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Tree {
    /// A tree for `model`. `focus` is the sidebar region's focus handle (a click on a row moves
    /// focus to it, so the arrow keys work straight away). `on_event` receives every
    /// [`TreeEvent`]; the owner applies it and passes the next model, since the tree keeps no
    /// selection or expanded state of its own.
    #[must_use]
    pub fn new(
        colors: Colors,
        model: TreeModel,
        focus: FocusHandle,
        on_event: impl Fn(TreeEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            colors,
            model: Rc::new(model),
            focus,
            on_event: Rc::new(on_event),
            on_menu: None,
            primary_bounds: Rc::default(),
        }
    }

    /// Calls `handler` when the user asks for a row's context menu. Set it before taking the
    /// [`Tree::key_handler`].
    #[must_use]
    pub fn on_context_menu(
        mut self,
        handler: impl Fn(RowKey, Point<Pixels>, bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_menu = Some(Rc::new(handler));
        self
    }

    /// The handler for key presses while the sidebar region has focus: Up, Down, Left, Right, Home
    /// and End (with Shift to extend). It consumes those keys; with a command, control or option
    /// held, or on an empty tree, it ignores them.
    #[must_use]
    pub fn key_handler(&self) -> KeyHandler {
        let model = Rc::clone(&self.model);
        let on_event = Rc::clone(&self.on_event);
        let on_menu = self.on_menu.clone();
        let primary_bounds = Rc::clone(&self.primary_bounds);
        Rc::new(move |event, window, cx| {
            let key = &event.keystroke;
            let m = key.modifiers;
            // `function` is deliberately not checked: macOS sets it on arrow keys.
            if model.is_empty() || m.control || m.alt || m.platform {
                return;
            }
            if key.key == "f10" && m.shift {
                let at = primary_bounds.get();
                if let (Some(open), Some(key), Some(at)) = (&on_menu, &model.primary, at) {
                    // Under the row's label, so the row stays readable.
                    let at = point(at.left() + px(icon_left()), at.bottom());
                    open(key.clone(), at, true, window, cx);
                }
                cx.stop_propagation();
                return;
            }
            let nav = match key.key.as_str() {
                "up" => NavKey::Up,
                "down" => NavKey::Down,
                "left" => NavKey::Left,
                "right" => NavKey::Right,
                "home" => NavKey::Home,
                "end" => NavKey::End,
                _ => return,
            };
            if let Some(tree_event) = model.nav_event(nav, m.shift) {
                on_event(tree_event, window, cx);
            }
            cx.stop_propagation();
        })
    }
}

/// How a press with these modifiers changes the selection: Shift extends, Command toggles.
#[must_use]
pub fn select_mode(shift: bool, command: bool) -> SelectMode {
    if command {
        SelectMode::Toggle
    } else if shift {
        SelectMode::Extend
    } else {
        SelectMode::Replace
    }
}

/// Label and glyph colours of a row (pure, so it is unit-tested).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RowLook {
    /// The label colour.
    pub label: gpui::Hsla,
    /// The item glyph colour.
    pub glyph: gpui::Hsla,
    /// The background fill, if any.
    pub fill: Option<gpui::Hsla>,
}

/// The look of a row. A selected row keeps `text.primary` for its label and uses the accent only
/// for the glyph (section 10.5 and the selected-item rule). An unselected suppressed row is dimmed
/// to `text.tertiary`; a *selected* suppressed row uses `text.secondary` for label and icon,
/// because `text.tertiary` over the selected tint is under 4.5:1 (section 2.5). The slashed-eye
/// glyph and the word "suppressed" in the name carry the state either way.
#[must_use]
pub fn row_look(colors: &Colors, state: &RowState, selected: bool, visual: VisualState) -> RowLook {
    let suppressed = matches!(state, RowState::Suppressed);
    let dimmed = if selected {
        colors.text_secondary
    } else {
        colors.text_tertiary
    };
    let label = if suppressed {
        dimmed
    } else {
        colors.text_primary
    };
    let glyph = if suppressed {
        dimmed
    } else if selected {
        colors.accent_text
    } else {
        colors.text_secondary
    };
    let fill = match visual {
        VisualState::Pressed => Some(colors.control_pressed),
        _ if selected => Some(colors.accent_subtle),
        VisualState::Hover => Some(colors.control_hover),
        _ => None,
    };
    RowLook { label, glyph, fill }
}

pub(crate) fn glyph_for(icon: crate::model::ItemIcon) -> Glyph {
    use crate::model::ItemIcon as I;
    match icon {
        I::Folder => Glyph::Folder,
        I::Body => Glyph::Body,
        I::Sketch => Glyph::Sketch,
        I::Extrude => Glyph::Extrude,
        I::Plane => Glyph::Plane,
        I::Origin => Glyph::Origin,
        I::Revolve => Glyph::Revolve,
        I::Fillet => Glyph::Fillet,
        I::Hole => Glyph::Hole,
        I::Boolean => Glyph::Boolean,
        I::Chamfer => Glyph::Chamfer,
    }
}

/// Average advance of a `body` character in points, used to guess whether a label is cut off
/// (a wrong guess only shows a redundant tooltip or misses one for a borderline label). Wide
/// scripts such as CJK are about 13 pt a character, so long labels in them may miss the tooltip.
const CHAR_WIDTH: f32 = 7.0;

/// Whether `label` probably doesn't fit its row in a sidebar `width` points wide.
#[must_use]
pub fn label_may_truncate(label: &str, depth: u16, width: f32, has_marker: bool) -> bool {
    let chrome = 2.0 * ROW_INSET
        + 2.0 * ROW_PAD
        + f32::from(depth) * INDENT
        + DISCLOSURE
        + 2.0 * GAP
        + tokens::ICON_SIZE
        + if has_marker {
            GAP + tokens::ICON_SIZE
        } else {
            0.0
        };
    #[allow(clippy::cast_precision_loss)]
    let needed = label.chars().count() as f32 * CHAR_WIDTH;
    needed > width - chrome
}

/// The trailing state glyph, its colour, and its tooltip text, for a row that isn't `Ok`.
pub(crate) fn state_marker(
    colors: &Colors,
    state: &RowState,
) -> Option<(Glyph, gpui::Hsla, &'static str)> {
    match state {
        RowState::Ok => None,
        RowState::Suppressed => Some((Glyph::Suppressed, colors.text_tertiary, "Suppressed")),
        RowState::Error(_) => Some((Glyph::Error, colors.status_danger, "Failed to build")),
        RowState::AiMade => Some((Glyph::AiMade, colors.text_secondary, "Made by Claude")),
    }
}

impl RenderOnce for Tree {
    #[allow(clippy::too_many_lines)]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            colors,
            model,
            focus,
            on_event,
            on_menu,
            primary_bounds,
        } = self;
        if model.is_empty() {
            return empty_state(
                &colors,
                Glyph::Body,
                "No parts yet",
                "Sketch a shape to get started.",
            )
            .into_any_element();
        }

        let view =
            window.use_keyed_state(("cad-tree-view", 0usize), cx, |_, _| TreeView::default());
        let view = view.read(cx);
        let visible: Vec<&TreeRow> = model.visible_rows().collect();
        if *view.scrolled_to.borrow() != model.primary {
            let at = model
                .primary
                .as_ref()
                .and_then(|p| visible.iter().position(|r| &r.key == p));
            // Remember the row only once it has been scrolled to: a cursor on a row that isn't
            // on screen yet (an ancestor is collapsed) is tried again on the next frame.
            if let Some(at) = at {
                view.scroll.scroll_to_item(at);
                view.scrolled_to.borrow_mut().clone_from(&model.primary);
            } else if model.primary.is_none() {
                *view.scrolled_to.borrow_mut() = None;
            }
        }

        let width = f32::from(view.scroll.bounds().size.width);
        let width = if width > 0.0 {
            width
        } else {
            tokens::SIDEBAR_WIDTH
        };
        let rows: Vec<AnyElement> = visible
            .iter()
            .map(|row| {
                let is_primary = model.primary.as_ref() == Some(&row.key);
                tree_row(
                    &colors,
                    row,
                    is_primary.then_some(&primary_bounds),
                    width,
                    &focus,
                    &on_event,
                    on_menu.as_ref(),
                    cx,
                )
            })
            .collect();

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                // Section header: its text lines up with the icons of the top-level rows.
                div()
                    .id("sidebar-tree-header")
                    .flex_none()
                    .h(px(tokens::SIZE_CONTROL_SMALL))
                    .mt(px(tokens::SPACE_2))
                    .pl(px(icon_left()))
                    .flex()
                    .items_center()
                    .type_step(tokens::TYPE_BODY_EMPHASIS)
                    .text_color(colors.text_secondary)
                    .child("Parts"),
            )
            .child(
                div()
                    .id("sidebar-tree")
                    .role(Role::Tree)
                    .aria_label("Parts and features")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(px(ROW_INSET))
                    .pb(px(tokens::SPACE_2))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&view.scroll)
                    .children(rows),
            )
            .into_any_element()
    }
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn tree_row(
    colors: &Colors,
    row: &TreeRow,
    // Where to note the row's bounds, for the primary row.
    primary: Option<&Rc<Cell<Option<Bounds<Pixels>>>>>,
    sidebar_width: f32,
    focus: &FocusHandle,
    on_event: &TreeHandler,
    on_menu: Option<&ContextMenuHandler>,
    cx: &App,
) -> AnyElement {
    let id = format!("tree-row-{}", row.key);
    let forced_state = forced(cx, &id);
    let visual = forced_state.unwrap_or(VisualState::Rest);
    let look = row_look(colors, &row.state, row.selected, visual);
    let hover = row_look(colors, &row.state, row.selected, VisualState::Hover);
    let pressed = row_look(colors, &row.state, row.selected, VisualState::Pressed);
    let real_pointer = forced_state.is_none();
    let marker = state_marker(colors, &row.state);
    let message = row.state.error_message().map(str::to_owned);
    // A tooltip names the row in full when its label may be cut off, and always explains a
    // state. The accessible name is never truncated: it is the whole label.
    let truncated = label_may_truncate(&row.label, row.depth, sidebar_width, marker.is_some());
    let tip = (marker.is_some() || truncated).then(|| {
        let note = message
            .clone()
            .or_else(|| marker.map(|(_, _, text)| text.to_owned()))
            .map(SharedString::from);
        (SharedString::from(row.label.clone()), note)
    });
    let tip_colors = *colors;

    let key = row.key.clone();
    let on_press = Rc::clone(on_event);
    let press_focus = focus.clone();
    let chevron_key = row.key.clone();
    let chevron_event = Rc::clone(on_event);
    let chevron_focus = focus.clone();
    let expanded = row.expanded;

    let disclosure = div()
        .id(SharedString::from(format!("{id}-disclosure")))
        .flex_none()
        .w(px(DISCLOSURE))
        .h(px(ROW_HEIGHT))
        .flex()
        .items_center()
        .text_color(colors.text_tertiary)
        .when_some(expanded, |d, open| {
            d.child(widgets::glyph(
                if open {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                },
                tokens::ICON_SIZE,
            ))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                // The chevron toggles without selecting the row, but still focuses the tree.
                window.focus(&chevron_focus, cx);
                chevron_event(
                    TreeEvent::Toggle {
                        key: chevron_key.clone(),
                        expanded: !open,
                    },
                    window,
                    cx,
                );
                cx.stop_propagation();
            })
        });

    div()
        .id(SharedString::from(id))
        .role(Role::TreeItem)
        .aria_label(SharedString::from(row.accessibility_label()))
        .aria_level(row.level())
        .aria_selected(row.selected)
        .when_some(expanded, StatefulInteractiveElement::aria_expanded)
        .when_some(message, StatefulInteractiveElement::aria_description)
        .when(
            primary.is_some(),
            StatefulInteractiveElement::aria_active_descendant,
        )
        .relative()
        .flex_none()
        .w_full()
        .h(px(ROW_HEIGHT))
        .pl(px(ROW_PAD + f32::from(row.depth) * INDENT))
        .pr(px(ROW_PAD))
        .flex()
        .items_center()
        .gap(px(GAP))
        .rounded(px(tokens::RADIUS_CONTROL))
        .type_step(tokens::TYPE_BODY)
        .text_color(look.label)
        .when_some(look.fill, Styled::bg)
        .when(real_pointer, |d| {
            d.hover(|s| match hover.fill {
                Some(fill) if !row.selected => s.bg(fill),
                _ => s,
            })
            .active(|s| match pressed.fill {
                Some(fill) => s.bg(fill),
                None => s,
            })
        })
        .when_some(primary.cloned(), |d, bounds| {
            d.child(
                canvas(move |b, _, _| bounds.set(Some(b)), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
        })
        .when_some(on_menu.cloned(), |d, open| {
            let key = row.key.clone();
            let focus = focus.clone();
            d.on_mouse_down(MouseButton::Right, move |e, window, cx| {
                window.focus(&focus, cx);
                open(key.clone(), e.position, false, window, cx);
                cx.stop_propagation();
            })
        })
        // Select on press, as macOS lists do.
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            window.focus(&press_focus, cx);
            on_press(
                TreeEvent::Select {
                    key: key.clone(),
                    mode: select_mode(e.modifiers.shift, e.modifiers.platform),
                },
                window,
                cx,
            );
        })
        .when_some(tip, |d, (label, note)| {
            d.tooltip(move |window, cx| {
                widgets::tooltip(tip_colors, label.clone(), None, note.clone(), window, cx)
            })
        })
        .child(disclosure)
        .child(
            div()
                .flex_none()
                .text_color(look.glyph)
                .child(widgets::glyph(glyph_for(row.icon), tokens::ICON_SIZE)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(SharedString::from(row.label.clone())),
        )
        .when_some(marker, |d, (glyph, color, _)| {
            d.child(
                div()
                    .flex_none()
                    .text_color(color)
                    .child(widgets::glyph(glyph, tokens::ICON_SIZE)),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;
    use crate::tokens::Material;

    #[test]
    fn modifiers_choose_the_select_mode() {
        assert_eq!(select_mode(false, false), SelectMode::Replace);
        assert_eq!(select_mode(true, false), SelectMode::Extend);
        assert_eq!(select_mode(false, true), SelectMode::Toggle);
        assert_eq!(select_mode(true, true), SelectMode::Toggle);
    }

    #[test]
    fn long_labels_are_flagged_for_a_tooltip_and_short_ones_are_not() {
        assert!(!label_may_truncate("Extrude 1", 2, 240.0, true));
        assert!(label_may_truncate(
            "A sketch with an unreasonably long name",
            1,
            240.0,
            false
        ));
        // The same label fits when the sidebar is wide, and deeper rows have less room.
        assert!(!label_may_truncate(
            "Countersunk hole for M3",
            0,
            360.0,
            false
        ));
        assert!(label_may_truncate(
            "Countersunk hole for M3",
            4,
            240.0,
            true
        ));
    }

    #[test]
    fn header_text_aligns_with_the_top_level_icons() {
        // inset + padding + disclosure slot + gap.
        assert!((icon_left() - 32.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_selected_row_keeps_primary_text_and_uses_the_accent_for_the_glyph() {
        for dark in [false, true] {
            let c = theme::colors(dark, Material::Opaque);
            let look = row_look(&c, &RowState::Ok, true, VisualState::Rest);
            assert_eq!(look.label, c.text_primary);
            assert_eq!(look.glyph, c.accent_text);
            assert_eq!(look.fill, Some(c.accent_subtle));
            let rest = row_look(&c, &RowState::Ok, false, VisualState::Rest);
            assert_eq!((rest.glyph, rest.fill), (c.text_secondary, None));
            let hover = row_look(&c, &RowState::Ok, false, VisualState::Hover);
            assert_eq!(hover.fill, Some(c.control_hover));
            let pressed = row_look(&c, &RowState::Ok, false, VisualState::Pressed);
            assert_eq!(pressed.fill, Some(c.control_pressed));
            let off = row_look(&c, &RowState::Suppressed, true, VisualState::Rest);
            assert_eq!((off.label, off.glyph), (c.text_secondary, c.text_secondary));
            let off = row_look(&c, &RowState::Suppressed, false, VisualState::Rest);
            assert_eq!((off.label, off.glyph), (c.text_tertiary, c.text_tertiary));
        }
    }

    #[test]
    fn every_unhealthy_state_has_a_glyph_and_a_tooltip_not_just_colour() {
        let c = theme::colors(false, Material::Opaque);
        assert!(state_marker(&c, &RowState::Ok).is_none());
        for state in [
            RowState::Suppressed,
            RowState::Error("x".into()),
            RowState::AiMade,
        ] {
            let (glyph, _, text) = state_marker(&c, &state).expect("a marker");
            assert_ne!(text, "");
            assert_ne!(glyph, Glyph::Layers);
        }
        let (error, _, _) = state_marker(&c, &RowState::Error(String::new())).expect("error");
        let (ai, _, _) = state_marker(&c, &RowState::AiMade).expect("ai");
        assert_ne!(error, ai);
    }
}
