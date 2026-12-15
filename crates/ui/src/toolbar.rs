//! Toolbar pieces (design-system.md sections 8, 9 and 10.2; task 2.21): the icon button, a group
//! and a divider.
//!
//! `cad-ui` knows nothing about commands (ADR 0007). The app resolves a command to its title,
//! glyph, live shortcut text and availability, and passes those in as plain values; the button
//! never hard-codes a shortcut.
//!
//! States: rest, hover, pressed, selected, keyboard focus and disabled, all from semantic tokens.
//! Each can be forced through [`crate::debug_states`] for goldens. Hover and pressed switch
//! instantly: the spec's `motion.fast` fade needs per-element animation state and is still owed
//! (see the task 2.21 notes in PROGRESS); when it lands, its duration must come from
//! [`crate::motion::MotionExt`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, Bounds, FocusHandle, Global, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, prelude::FluentBuilder as _, px,
};

use crate::debug_states::{VisualState, forced};
use crate::theme::Colors;
use crate::tokens;
use crate::widgets::{self, Glyph};

/// The minimum hit target of every button (`size.control.regular`).
pub const HIT_TARGET: f32 = tokens::SIZE_CONTROL_REGULAR;

/// Where each button was last painted, by button id. Layout tests install it with
/// [`HitRects::install`] to assert hit targets; when it is not installed (always, in the app) a
/// button does no extra work.
#[derive(Clone, Default)]
pub struct HitRects(Rc<RefCell<HashMap<String, Bounds<Pixels>>>>);

impl Global for HitRects {}

impl HitRects {
    /// Installs a fresh recorder on `cx` and returns a handle to read it.
    pub fn install(cx: &mut App) -> Self {
        let rects = Self::default();
        cx.set_global(rects.clone());
        rects
    }

    /// Every recorded `(button id, bounds)`, sorted by id.
    #[must_use]
    pub fn all(&self) -> Vec<(String, Bounds<Pixels>)> {
        let mut all: Vec<_> = self
            .0
            .borrow()
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }
}

struct NavEntry {
    id: SharedString,
    handle: FocusHandle,
}

#[derive(Default)]
struct NavState {
    /// The button that holds the toolbar's one Tab stop.
    current: Option<SharedString>,
    /// The enabled buttons in visual order, as painted in the latest frame.
    entries: Vec<NavEntry>,
    /// Which button held focus when the last frame began, so a focus change can move the stop
    /// while a click (which moves the stop without taking focus) cannot be undone by it.
    last_focused: Option<SharedString>,
    /// The button that held both the stop and focus was dimmed: the next stop takes focus.
    refocus: bool,
}

/// Roving focus for a toolbar (section 10.2): the whole toolbar is one Tab stop, Left and Right
/// move between its enabled buttons (without wrapping; dimmed buttons are skipped) and Tab leaves.
///
/// The owner keeps one `ToolbarNav`, calls [`ToolbarNav::begin`] each time it builds the
/// toolbar, and gives it to every button with [`ToolButton::nav`]. Buttons register themselves
/// in render order, so that order is the arrow order.
#[derive(Clone, Default)]
pub struct ToolbarNav(Rc<RefCell<NavState>>);

impl ToolbarNav {
    /// A fresh navigator.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a frame, before any button renders: if focus has moved onto a button since the last
    /// frame the Tab stop follows it, and the stop is dropped if its button has gone (the first
    /// enabled button then takes it). Then last frame's buttons are forgotten.
    pub fn begin(&self, window: &Window) {
        let mut s = self.0.borrow_mut();
        let focused = s
            .entries
            .iter()
            .find(|e| e.handle.is_focused(window))
            .map(|e| e.id.clone());
        if focused != s.last_focused {
            if focused.is_some() {
                s.current.clone_from(&focused);
            }
            s.last_focused = focused;
        }
        let keep = s
            .current
            .as_ref()
            .is_some_and(|c| s.entries.iter().any(|e| &e.id == c));
        if !keep {
            s.current = None;
        }
        // No enabled button was painted last frame: nobody can take focus over from a dimmed
        // holder now, so forget it; a button enabled much later must not steal focus.
        if s.entries.is_empty() {
            s.refocus = false;
        }
        s.entries.clear();
    }

    /// The button that holds the Tab stop, if any.
    #[must_use]
    pub fn current(&self) -> Option<SharedString> {
        self.0.borrow().current.clone()
    }

    fn register(&self, id: &SharedString, handle: &FocusHandle) {
        let mut s = self.0.borrow_mut();
        // A frame can render a button more than once; it keeps its first position.
        if let Some(e) = s.entries.iter_mut().find(|e| &e.id == id) {
            e.handle = handle.clone();
        } else {
            s.entries.push(NavEntry {
                id: id.clone(),
                handle: handle.clone(),
            });
        }
    }

    /// A dimmed button renders: if it held the stop, drop it (and remember to move focus when the
    /// button also had focus) and draw another frame so the next enabled button takes it.
    fn release(&self, id: &SharedString, handle: &FocusHandle, window: &mut Window) {
        let mut s = self.0.borrow_mut();
        if s.current.as_ref() == Some(id) {
            s.current = None;
            s.refocus |= handle.is_focused(window);
            window.refresh();
        }
    }

    /// An enabled button renders while nobody holds the stop: it takes it (and focus, when the
    /// previous holder had it).
    fn claim(&self, id: &SharedString, handle: &FocusHandle, window: &mut Window, cx: &mut App) {
        let mut s = self.0.borrow_mut();
        s.current = Some(id.clone());
        if std::mem::take(&mut s.refocus) {
            let handle = handle.clone();
            window.defer(cx, move |window, cx| window.focus(&handle, cx));
        }
    }

    fn set_current(&self, id: &SharedString) {
        self.0.borrow_mut().current = Some(id.clone());
    }

    /// The enabled button next to `id` in direction `dir` (-1 or 1), if there is one.
    fn neighbour(&self, id: &SharedString, dir: isize) -> Option<(SharedString, FocusHandle)> {
        let s = self.0.borrow();
        let at = s.entries.iter().position(|e| &e.id == id)?;
        let to = at.checked_add_signed(dir)?;
        s.entries.get(to).map(|e| (e.id.clone(), e.handle.clone()))
    }
}

/// What a button looks like when selected.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ButtonStyle {
    /// A toolbar tool: the selected tool shows an `accent.text` glyph over `accent.subtle`.
    #[default]
    Tool,
    /// A segment of a segmented control: the selected segment shows a `control.selected` thumb and
    /// a `text.primary` glyph.
    Segment,
}

type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// An icon button with an accessible name and a tooltip.
#[derive(IntoElement)]
pub struct ToolButton {
    id: SharedString,
    glyph: Glyph,
    label: SharedString,
    colors: Colors,
    style: ButtonStyle,
    shortcut: Option<SharedString>,
    selected: Option<bool>,
    disabled: Option<SharedString>,
    on_click: Option<ClickHandler>,
    nav: Option<ToolbarNav>,
}

impl ToolButton {
    /// A button named `label` (also its tooltip title and accessibility name). `id` must be
    /// unique in the window; it is also the key of the forced-state override.
    #[must_use]
    pub fn new(
        id: impl Into<SharedString>,
        glyph: Glyph,
        label: impl Into<SharedString>,
        colors: Colors,
    ) -> Self {
        Self {
            id: id.into(),
            glyph,
            label: label.into(),
            colors,
            style: ButtonStyle::Tool,
            shortcut: None,
            selected: None,
            disabled: None,
            on_click: None,
            nav: None,
        }
    }

    /// The look of the selected state.
    #[must_use]
    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    /// The shortcut text shown in the tooltip, as the app read it from the live keymap.
    #[must_use]
    pub fn shortcut(mut self, shortcut: Option<SharedString>) -> Self {
        self.shortcut = shortcut;
        self
    }

    /// Makes this a selectable button (a tool, a segment or a toggle) and sets whether it is
    /// selected. Only selectable buttons expose a selected state to assistive technology.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Dims the button. `reason` is shown in the tooltip and exposed as the accessibility
    /// description.
    #[must_use]
    pub fn disabled(mut self, reason: Option<SharedString>) -> Self {
        self.disabled = Some(reason.unwrap_or_default());
        self
    }

    /// Makes the button part of a toolbar's roving focus.
    #[must_use]
    pub fn nav(mut self, nav: &ToolbarNav) -> Self {
        self.nav = Some(nav.clone());
        self
    }

    /// Called on a click or on Space or Return while focused. Never called when disabled.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// Which wash and glyph colour a button paints for `state` (pure, so it is unit-tested).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// The background wash.
    pub fill: Option<gpui::Hsla>,
    /// The glyph colour.
    pub glyph: gpui::Hsla,
}

/// The look of a button in `state`. `selected` only matters at rest, on hover and on focus; a
/// pressed or disabled button looks pressed or disabled either way.
#[must_use]
pub fn look(colors: &Colors, style: ButtonStyle, selected: bool, state: VisualState) -> Look {
    let selected_look = match style {
        ButtonStyle::Tool => Look {
            fill: Some(colors.accent_subtle),
            glyph: colors.accent_text,
        },
        ButtonStyle::Segment => Look {
            fill: Some(colors.control_selected),
            glyph: colors.text_primary,
        },
    };
    match state {
        VisualState::Disabled => Look {
            fill: None,
            glyph: colors.text_disabled,
        },
        VisualState::Pressed => Look {
            fill: Some(colors.control_pressed),
            glyph: if selected {
                selected_look.glyph
            } else {
                colors.text_primary
            },
        },
        VisualState::Hover | VisualState::Rest | VisualState::Focus if selected => selected_look,
        VisualState::Hover => Look {
            fill: Some(colors.control_hover),
            glyph: colors.text_primary,
        },
        VisualState::Rest | VisualState::Focus => Look {
            fill: None,
            glyph: colors.text_secondary,
        },
    }
}

impl RenderOnce for ToolButton {
    #[allow(clippy::too_many_lines)]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = self.colors;
        let disabled = self.disabled.is_some();
        let forced_state = forced(cx, &self.id);
        let state = match forced_state {
            Some(s) => s,
            None if disabled => VisualState::Disabled,
            None => VisualState::Rest,
        };
        // Focus: the handle lives as long as the button is rendered; the ring shows only for
        // keyboard focus (section 9).
        let focus = window
            .use_keyed_state((self.id.clone(), 0usize), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let ring = match forced_state {
            Some(s) => s == VisualState::Focus,
            None => !disabled && focus.is_focused(window) && window.last_input_was_keyboard(),
        };
        // Roving focus: register, take the Tab stop when focused (or when nobody has it), and
        // report whether this button is the stop.
        let tab_stop = match &self.nav {
            Some(nav) if !disabled => {
                nav.register(&self.id, &focus);
                if nav.current().is_none() {
                    nav.claim(&self.id, &focus, window, cx);
                }
                nav.current().as_ref() == Some(&self.id)
            }
            Some(nav) => {
                nav.release(&self.id, &focus, window);
                false
            }
            None => !disabled,
        };
        let selected = self.selected.unwrap_or(false);
        let click_nav = self.nav.clone().filter(|_| !disabled);
        let click_id = self.id.clone();
        let arrows = self.nav.clone().filter(|_| !disabled);
        let key_id = self.id.clone();
        let rest = look(&c, self.style, selected, state);
        let hover = look(&c, self.style, selected, VisualState::Hover);
        let pressed = look(&c, self.style, selected, VisualState::Pressed);
        let radius = match self.style {
            ButtonStyle::Tool => tokens::RADIUS_CONTROL,
            ButtonStyle::Segment => tokens::RADIUS_SEGMENT_THUMB,
        };

        let label = self.label.clone();
        let tooltip_label = self.label;
        let shortcut = self.shortcut.clone();
        let note = self.disabled.clone().filter(|r| !r.is_empty());
        let describe = note.clone();
        let handler = self.on_click.filter(|_| !disabled);
        let inert_state = forced_state.is_some() || disabled;
        let rects = cx.try_global::<HitRects>().cloned();
        let key = self.id.to_string();

        div()
            .id(self.id.clone())
            .role(Role::Button)
            .aria_label(label)
            .when_some(self.selected, StatefulInteractiveElement::aria_selected)
            .when_some(describe, StatefulInteractiveElement::aria_description)
            .when_some(
                self.shortcut.clone(),
                StatefulInteractiveElement::aria_keyshortcuts,
            )
            .relative()
            .flex_none()
            .w(px(HIT_TARGET))
            .h(px(HIT_TARGET))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius))
            .text_color(rest.glyph)
            .when_some(rest.fill, Styled::bg)
            .when(!disabled, |d| {
                d.track_focus(&focus.tab_stop(tab_stop)).cursor_pointer()
            })
            // Real hover and press feedback, unless a state is forced (goldens) or the button is
            // dimmed.
            .when(!inert_state, |d| {
                d.hover(|s| {
                    let s = s.text_color(hover.glyph);
                    match hover.fill {
                        Some(fill) => s.bg(fill),
                        None => s,
                    }
                })
                .active(|s| {
                    let s = s.text_color(pressed.glyph);
                    match pressed.fill {
                        Some(fill) => s.bg(fill),
                        None => s,
                    }
                })
            })
            // A click does not take keyboard focus (macOS toolbars don't): shortcuts of whatever
            // had focus, the viewport above all, keep working. The click still moves the toolbar's
            // Tab stop. GPUI's focus-on-press runs after this listener unless it is prevented.
            .when(!disabled, |d| {
                d.on_mouse_down(MouseButton::Left, move |_, window, _| {
                    window.prevent_default();
                    if let Some(nav) = &click_nav {
                        nav.set_current(&click_id);
                        window.refresh();
                    }
                })
            })
            .when_some(arrows, |d, nav| d.on_key_down(arrow_keys(nav, key_id)))
            .when_some(handler, |d, handler| {
                d.on_click(move |_, window, cx| handler(window, cx))
            })
            .tooltip(move |window, cx| {
                widgets::tooltip(
                    c,
                    tooltip_label.clone(),
                    shortcut.clone(),
                    note.clone(),
                    window,
                    cx,
                )
            })
            .when_some(rects, |d, rects| {
                d.child(
                    canvas(
                        move |b, _, _| {
                            rects.0.borrow_mut().insert(key.clone(), b);
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .child(widgets::glyph(self.glyph, tokens::ICON_SIZE))
            .when(ring, |d| d.child(button_focus_ring(&c, radius)))
    }
}

/// The 2 pt keyboard focus ring of a small control (section 9): an overlay `space.1` outside
/// the control box, with a gap of `focus.ring.offset` between the box and the ring, and a radius
/// concentric with the control (control radius + `space.1`).
#[must_use]
pub fn button_focus_ring(colors: &Colors, control_radius: f32) -> gpui::Div {
    div()
        .absolute()
        .top(px(-tokens::SPACE_1))
        .left(px(-tokens::SPACE_1))
        .right(px(-tokens::SPACE_1))
        .bottom(px(-tokens::SPACE_1))
        .rounded(px(control_radius + tokens::SPACE_1))
        .border(px(tokens::FOCUS_RING_WIDTH))
        .border_color(colors.border_focus)
}

/// A run of related buttons with `space.2` between them (section 10.2).
#[must_use]
pub fn group(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(label)
        .flex()
        .items_center()
        .gap(px(tokens::SPACE_2))
}

/// The hairline that separates two groups, one control tall in the middle of the band.
#[must_use]
pub fn divider(colors: &Colors, window: &Window) -> gpui::Div {
    div()
        .flex_none()
        .w(px(1.0 / window.scale_factor().max(1.0)))
        .h(px(tokens::SIZE_CONTROL_SMALL))
        .bg(colors.border_hairline)
}

/// The Left and Right handler of the button `id`: moves focus (and the Tab stop) to the
/// neighbouring enabled button, if there is one.
fn arrow_keys(
    nav: ToolbarNav,
    id: SharedString,
) -> impl Fn(&gpui::KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let key = &event.keystroke;
        if key.modifiers.modified() {
            return;
        }
        let dir = match key.key.as_str() {
            "left" => -1,
            "right" => 1,
            _ => return,
        };
        if let Some((next, handle)) = nav.neighbour(&id, dir) {
            nav.set_current(&next);
            window.focus(&handle, cx);
            window.refresh();
            cx.stop_propagation();
        }
    }
}
