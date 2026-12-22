//! The switch (design-system.md section 10.8; task 2.26): a 38 x 22 pt on/off control.
//!
//! **Own component, not the `gpui-component` switch.** The stock one draws with its own theme
//! keys, a 2 px focus border and its own label slot, and puts no accessible name or toggled
//! state on the node we need. A switch is a pill, a thumb and a focus handle, so it is cheaper
//! to draw it from tokens than to restyle and re-test the stock one.
//!
//! - **Controlled.** The owner stores the state and passes it back as `on`; a click or Space
//!   calls `on_change` with the new value.
//! - **Keyboard.** One Tab stop; Space (or Return, as `on_click` does for a focused element)
//!   toggles. The ring shows for keyboard focus only.
//! - **Look.** Off: `control.fill` track with a 1 px `border.control` outline (the fill alone is
//!   about 1.1:1 against the panel, so the outline carries the 3:1 non-text contrast). On:
//!   `accent.default` track. The thumb is `text.on-accent` with `elevation.1`.
//! - **Dimmed.** A dimmed switch has a 60 % white thumb in both states and casts no shadow.
//! - **Motion.** The thumb slides for `motion.base` (instant under Reduce Motion), ease-out.
//! - **Accessibility.** `Role::Switch` named by the row label, with a toggled state.

use std::rc::Rc;

use gpui::{
    AnimationExt as _, App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::debug_states::{VisualState, forced};
use crate::motion::MotionExt as _;
use crate::theme::{self, Colors};
use crate::tokens;
use crate::toolbar::button_focus_ring;

/// Track width.
pub const WIDTH: f32 = 38.0;
/// Track height; the track's radius is half of it.
pub const HEIGHT: f32 = 22.0;
/// Inset of the thumb from the track.
pub const INSET: f32 = tokens::SPACE_0_5;
/// Thumb diameter.
pub const THUMB: f32 = HEIGHT - 2.0 * INSET;

/// The track always has a 1 px border (transparent when on), so the thumb is placed inside it
/// and does not shift when the state changes.
const BORDER: f32 = 1.0;
/// Gap between the thumb and the track's inner edge.
const MARGIN: f32 = INSET - BORDER;

/// The thumb's left edge, inside the border, for an off (`0.0`) to on (`1.0`) position `t`.
#[must_use]
pub fn thumb_left(t: f32) -> f32 {
    MARGIN + t.clamp(0.0, 1.0) * (WIDTH - 2.0 * BORDER - THUMB - 2.0 * MARGIN)
}

/// A colour.
type Tint = gpui::Hsla;

type ChangeHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Where the thumb was and whether it is mid-slide; kept between frames.
struct SlideState {
    on: bool,
    generation: usize,
}

/// A switch. `id` must be unique in the window (it is also the key of the forced-state
/// override); `label` is its accessibility name.
#[derive(IntoElement)]
pub struct Switch {
    id: SharedString,
    label: SharedString,
    on: bool,
    colors: Colors,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    /// A switch named `label`, showing `on`.
    #[must_use]
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        on: bool,
        colors: Colors,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on,
            colors,
            disabled: false,
            on_change: None,
        }
    }

    /// Dims the switch: it cannot be focused or toggled.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with the new state when the user toggles it.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// How a switch paints (pure, so it is unit-tested).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SwitchLook {
    /// Track fill.
    pub track: gpui::Hsla,
    /// Track outline, if any.
    pub outline: Option<gpui::Hsla>,
    /// Thumb fill.
    pub thumb: gpui::Hsla,
}

/// The look for `on` in `state`.
#[must_use]
pub fn switch_look(c: &Colors, on: bool, state: VisualState) -> SwitchLook {
    match (on, state) {
        (true, VisualState::Disabled) => SwitchLook {
            track: c.accent_default.opacity(0.4),
            outline: None,
            thumb: c.text_on_accent.opacity(0.6),
        },
        (false, VisualState::Disabled) => SwitchLook {
            track: c.control_disabled,
            outline: Some(c.border_hairline),
            thumb: c.text_on_accent.opacity(0.6),
        },
        (true, s) => SwitchLook {
            track: match s {
                VisualState::Hover => c.accent_hover,
                VisualState::Pressed => c.accent_pressed,
                _ => c.accent_default,
            },
            outline: None,
            thumb: c.text_on_accent,
        },
        (false, s) => SwitchLook {
            track: match s {
                VisualState::Hover => lift(c.control_fill, c.control_hover, 1),
                VisualState::Pressed => lift(c.control_fill, c.control_hover, 2),
                _ => c.control_fill,
            },
            outline: Some(c.border_control),
            thumb: c.text_on_accent,
        },
    }
}

/// `base` made denser by `times` steps of `by`'s alpha (a translucent fill over a translucent
/// fill does not blend visibly with `Hsla::blend`, so the state step is added to the alpha).
fn lift(base: Tint, by: Tint, times: u8) -> Tint {
    let mut h = base;
    h.a = (base.a + by.a * f32::from(times)).min(1.0);
    h
}

impl RenderOnce for Switch {
    #[allow(clippy::too_many_lines)]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = self.colors;
        let forced_state = forced(cx, &self.id);
        let off = self.disabled || forced_state == Some(VisualState::Disabled);
        let on = self.on;
        let handle = window
            .use_keyed_state((self.id.clone(), 0usize), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let ring = !off
            && (forced_state == Some(VisualState::Focus)
                || (window.last_input_was_keyboard() && handle.is_focused(window)));
        let state = match forced_state {
            Some(VisualState::Focus) | None if off => VisualState::Disabled,
            Some(VisualState::Focus) | None => VisualState::Rest,
            Some(s) => s,
        };
        let rest = switch_look(&c, on, state);
        let hover = switch_look(&c, on, VisualState::Hover);
        let pressed = switch_look(&c, on, VisualState::Pressed);
        let inert = forced_state.is_some() || off;

        // The thumb slides when `on` changes (not on the first frame).
        let slide_state = window.use_keyed_state(
            (SharedString::from(format!("{}-slide", self.id)), 0usize),
            cx,
            |_, _| SlideState { on, generation: 0 },
        );
        let (from_on, generation) = slide_state.update(cx, |s, _| {
            let from_on = s.on;
            if s.on != on {
                s.on = on;
                s.generation += 1;
            }
            (from_on, s.generation)
        });
        let duration = cx.motion_base();
        let slide = generation > 0 && from_on != on && !duration.is_zero();
        let target = if on { 1.0_f32 } else { 0.0 };
        let thumb = div()
            .absolute()
            .top(px(MARGIN))
            .size(px(THUMB))
            .rounded_full()
            .bg(rest.thumb)
            .when(!off, |d| d.shadow(theme::shadows(&c, tokens::ELEVATION_1)));
        let thumb = if slide {
            let from = 1.0 - target;
            thumb
                .left(px(thumb_left(from)))
                .with_animation(
                    ElementId::NamedInteger(format!("{}-thumb", self.id).into(), generation as u64),
                    gpui::Animation::new(duration).with_easing(ease_out),
                    move |d, t| d.left(px(thumb_left(from + (target - from) * t))),
                )
                .into_any_element()
        } else {
            thumb.left(px(thumb_left(target))).into_any_element()
        };

        // The track is 22 pt tall; the element around it is the 28 pt target.
        let group = SharedString::from(format!("{}-group", self.id));
        let track = div()
            .id(SharedString::from(format!("{}-track", self.id)))
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .rounded_full()
            .bg(rest.track)
            .border_1()
            .border_color(rest.outline.unwrap_or(c.border_control.opacity(0.0)))
            .when(!inert, |d| {
                d.group_hover(group.clone(), |s| s.bg(hover.track))
                    .group_active(group.clone(), |s| s.bg(pressed.track))
            })
            .child(thumb)
            .when(ring, |d| d.child(button_focus_ring(&c, HEIGHT / 2.0)));

        let on_change = self.on_change;
        let activate = on_change.clone();
        let selector = self.id.to_string();
        div()
            .debug_selector(move || selector)
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.label)
            // This GPUI has no `aria_disabled`: say why it does not respond.
            .when(off, |d| d.aria_description("Read-only"))
            .aria_toggled(if on {
                gpui::accesskit::Toggled::True
            } else {
                gpui::accesskit::Toggled::False
            })
            .group(group.clone())
            .flex_none()
            .flex()
            .items_center()
            .h(px(tokens::SIZE_CONTROL_REGULAR))
            .when(!off, |d| {
                d.track_focus(&handle.clone().tab_stop(true))
                    .cursor_pointer()
                    // A click focuses the switch (so Space works next); the ring shows for
                    // keyboard focus only.
                    .on_mouse_down(MouseButton::Left, {
                        let handle = handle.clone();
                        move |_, window, cx| {
                            window.prevent_default();
                            window.focus(&handle, cx);
                        }
                    })
                    .on_click(move |_, window, cx| {
                        if let Some(change) = &activate {
                            change(!on, window, cx);
                        }
                    })
            })
            .child(track)
    }
}

/// `motion.base` easing: ease-out (cubic).
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::Material;

    #[test]
    fn thumb_travels_between_the_two_insets() {
        assert!((thumb_left(0.0) - MARGIN).abs() < 1e-6);
        // Inner width is WIDTH - 2 borders; the thumb ends MARGIN short of the inner edge.
        let inner = WIDTH - 2.0 * BORDER;
        assert!((thumb_left(1.0) + THUMB + MARGIN - inner).abs() < 1e-6);
        assert!((thumb_left(-3.0) - thumb_left(0.0)).abs() < 1e-6, "clamped");
        assert!((thumb_left(7.0) - thumb_left(1.0)).abs() < 1e-6, "clamped");
    }

    #[test]
    fn looks_follow_the_state() {
        for dark in [false, true] {
            let c = theme::colors(dark, Material::Opaque);
            let on = switch_look(&c, true, VisualState::Rest);
            assert_eq!(on.track, c.accent_default);
            assert_eq!(on.outline, None);
            assert_eq!(on.thumb, c.text_on_accent);
            let off = switch_look(&c, false, VisualState::Rest);
            assert_eq!(off.track, c.control_fill);
            assert_eq!(
                off.outline,
                Some(c.border_control),
                "the outline carries 3:1"
            );
            assert_ne!(
                switch_look(&c, true, VisualState::Hover).track,
                on.track,
                "on: hover darkens"
            );
            assert_eq!(
                switch_look(&c, true, VisualState::Pressed).track,
                c.accent_pressed
            );
            assert_ne!(switch_look(&c, false, VisualState::Hover).track, off.track);
            let dim = switch_look(&c, false, VisualState::Disabled);
            assert_eq!(dim.thumb, c.text_on_accent.opacity(0.6));
            assert_ne!(switch_look(&c, true, VisualState::Disabled).track, on.track);
        }
    }
}
