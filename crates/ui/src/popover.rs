//! The popover (design-system.md section 10.9; task 2.28): a titled panel next to the control that
//! opened it, and the surface it shares with [`crate::menu`].
//!
//! The owner creates a [`Popover`] when its trigger is pressed, renders it as the last child of
//! the window's content, and drops it on [`PopoverEvent::Closed`]. By then focus is back on the
//! trigger, unless the user moved it elsewhere themselves.
//!
//! It closes on Escape (a field inside takes Escape first while it has something to revert), on a
//! press outside, and when focus leaves it. It sits 8 pt below the trigger, or above it when there
//! is no room below, and never leaves the window.
//!
//! **Accessibility.** A `Dialog` named by its trigger.

use gpui::{
    AnimationExt as _, AnyElement, AnyView, App, Bounds, Context, EventEmitter, FocusHandle,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, anchored, div, point,
    px,
};

use crate::motion::MotionExt as _;
use crate::theme::{self, Colors};
use crate::tokens;

/// Gap between the trigger and the panel.
pub const GAP: f32 = tokens::SPACE_2;
/// The panel keeps this far from the window's edges.
pub const WINDOW_MARGIN: f32 = tokens::SPACE_2;
/// How far the panel rises while it fades in.
pub const RISE: f32 = tokens::SPACE_1;

/// One device pixel, the width of every hairline (section 5).
pub(crate) fn hairline(window: &Window) -> Pixels {
    px(1.0 / window.scale_factor().max(1.0))
}

/// The panel popovers and menus are drawn on: overlay surface, hairline, corners and shadow.
pub(crate) fn surface(colors: &Colors, window: &Window) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .bg(colors.surface_overlay)
        .border(hairline(window))
        .border_color(colors.border_hairline)
        .rounded(px(tokens::RADIUS_POPOVER))
        .shadow(theme::shadows(colors, tokens::ELEVATION_2))
}

/// Fades `panel` in with a small rise over `motion.base`; instant under Reduce Motion. The rise
/// uses `top`, which doesn't change the panel's measured size, so its placement holds still.
pub(crate) fn appear(
    id: &'static str,
    panel: impl IntoElement + Styled + 'static,
    cx: &App,
) -> AnyElement {
    let duration = cx.motion_base();
    if duration.is_zero() {
        return panel.into_any_element();
    }
    panel
        .relative()
        .with_animation(
            id,
            gpui::Animation::new(duration).with_easing(|t| 1.0 - (1.0 - t).powi(3)),
            |d, t| d.opacity(t).top(px(RISE * (1.0 - t))),
        )
        .into_any_element()
}

/// The layer under an open panel: it covers the window so nothing behind hears the pointer, and
/// any press on it asks to close.
pub(crate) fn backdrop(
    id: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .on_any_mouse_down(move |_, window, cx| {
            // The press only closes: it doesn't move focus or start anything behind.
            window.prevent_default();
            cx.stop_propagation();
            on_press(window, cx);
        })
}

/// What a popover tells its owner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PopoverEvent {
    /// It closed: drop it.
    Closed,
}

/// An open popover.
pub struct Popover {
    label: SharedString,
    trigger_bounds: Bounds<Pixels>,
    trigger: FocusHandle,
    content: AnyView,
    colors: Colors,
    focus: FocusHandle,
    closed: bool,
    _focus_out: Subscription,
}

impl EventEmitter<PopoverEvent> for Popover {}

impl Popover {
    /// Opens a popover showing `content` for the control at `trigger_bounds` (window coordinates)
    /// whose focus handle is `trigger`, and focuses it. `label` is its accessible name: the
    /// trigger's own.
    pub fn new(
        label: impl Into<SharedString>,
        trigger_bounds: Bounds<Pixels>,
        trigger: FocusHandle,
        content: AnyView,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Focus went elsewhere by itself (F6, a click handled by someone else): close, and leave
        // focus where the user put it. An inactive window also reports focus as lost, but the
        // popover still has it: it stays open while the user is in another app.
        let focus_out = cx.on_focus_out(&focus, window, |this, _, window, cx| {
            if !this.focus.contains_focused(window, cx) {
                this.finish(cx);
            }
        });
        Self {
            label: label.into(),
            trigger_bounds,
            trigger,
            content,
            colors,
            focus,
            closed: false,
            _focus_out: focus_out,
        }
    }

    /// Switches the semantic colors (a theme change while it is open).
    pub fn set_colors(&mut self, colors: Colors, cx: &mut Context<Self>) {
        self.colors = colors;
        cx.notify();
    }

    /// Closes it and gives focus back to the trigger.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.closed {
            self.trigger.focus(window, cx);
        }
        self.finish(cx);
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if !self.closed {
            self.closed = true;
            cx.emit(PopoverEvent::Closed);
        }
    }
}

impl Focusable for Popover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Popover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let panel = surface(&self.colors, window)
            .id("popover")
            .debug_selector(|| "popover".to_owned())
            .role(Role::Dialog)
            .aria_label(self.label.clone())
            .track_focus(&self.focus)
            .tab_group()
            .p(px(tokens::SPACE_3))
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            // In the bubble phase, so a field inside reverts its draft first.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    this.close(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.content.clone());
        backdrop("popover-backdrop", move |window, cx| {
            let _ = weak.update(cx, |this, cx| this.close(window, cx));
        })
        .child(
            anchored()
                .attach(self.trigger_bounds, gpui::Anchor::BottomLeft)
                .offset(point(px(0.0), px(GAP)))
                .snap_to_window_with_margin(px(WINDOW_MARGIN))
                .child(appear("popover-in", panel, cx)),
        )
    }
}
