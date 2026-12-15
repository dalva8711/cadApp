//! The segmented control (design-system.md section 10.4; task 2.22): a track, a thumb that slides
//! to the selected segment, radio-group semantics and arrow keys. A general widget: the toolbar's
//! appearance switch and the Settings window both use it.
//!
//! - **Segments** show a glyph (the label is then the tooltip and the accessibility name) or their
//!   label as text. All segments of one control share one width (the widest), so the thumb is a
//!   plain fraction of the track.
//! - **Selection follows focus.** Left, Up, Right, Down, Home and End move focus to the next
//!   enabled segment and select it (one `on_change` per change). The control is controlled: the
//!   owner stores the index and passes it back as `selected`.
//! - **One Tab stop**: the selected segment (the first enabled one if it is dimmed). Inside a
//!   toolbar, give the control the toolbar's [`ToolbarNav`]: it then takes one place in the
//!   toolbar's arrow order, and Left on the first segment or Right on the last one hands focus to
//!   the neighbouring toolbar button instead of stopping (see design-system.md section 10.2).
//! - **Motion**: the thumb slides for `motion.base` (from [`MotionExt`], so instant under Reduce
//!   Motion), ease-out.
//! - **Accessibility**: a labelled `RadioGroup`; every segment a `RadioButton` with `selected` and
//!   `toggled` (the native tree exposes that as `AXRadioButton`, task 2.9).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnimationExt as _, App, ElementId, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    canvas, div, prelude::FluentBuilder as _, px, relative,
};

use crate::debug_states::{VisualState, forced};
use crate::motion::MotionExt as _;
use crate::theme::{self, Colors, TypeStyle as _};
use crate::tokens;
use crate::toolbar::{HitRects, ToolbarNav, button_focus_ring};
use crate::widgets::{self, Glyph};

/// One segment: an icon (named by `label`) or a text label.
#[derive(Clone)]
pub struct Segment {
    glyph: Option<Glyph>,
    label: SharedString,
    disabled: bool,
}

impl Segment {
    /// A segment showing `label`.
    #[must_use]
    pub fn text(label: impl Into<SharedString>) -> Self {
        Self {
            glyph: None,
            label: label.into(),
            disabled: false,
        }
    }

    /// A segment showing `glyph`; `label` is its tooltip and accessibility name.
    #[must_use]
    pub fn icon(glyph: Glyph, label: impl Into<SharedString>) -> Self {
        Self {
            glyph: Some(glyph),
            label: label.into(),
            disabled: false,
        }
    }

    /// Dims this segment: it cannot be chosen and arrows skip it.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A key that moves the selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    /// Left or Up.
    Prev,
    /// Right or Down.
    Next,
    /// Home.
    First,
    /// End.
    Last,
}

impl Move {
    /// The move a key name stands for.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "left" | "up" => Some(Self::Prev),
            "right" | "down" => Some(Self::Next),
            "home" => Some(Self::First),
            "end" => Some(Self::Last),
            _ => None,
        }
    }
}

/// The segment a [`Move`] from `from` lands on: the neighbouring enabled segment (no wrapping),
/// the first or last enabled one, or `None` if there is nowhere to go. Pure.
#[must_use]
pub fn step(enabled: &[bool], from: usize, mv: Move) -> Option<usize> {
    let on = |i: &usize| enabled.get(*i).copied().unwrap_or(false);
    let to = match mv {
        Move::Prev => (0..from.min(enabled.len())).rev().find(on),
        Move::Next => (from.saturating_add(1)..enabled.len()).find(on),
        Move::First => (0..enabled.len()).find(on),
        Move::Last => (0..enabled.len()).rev().find(on),
    };
    to.filter(|t| *t != from)
}

/// The segment that holds the Tab stop: `selected` if it is enabled, else the first enabled one.
#[must_use]
pub fn stop_index(enabled: &[bool], selected: usize) -> Option<usize> {
    if enabled.get(selected).copied().unwrap_or(false) {
        Some(selected)
    } else {
        enabled.iter().position(|e| *e)
    }
}

/// The thumb's position, in segments from the left, at animation progress `t` (0 to 1) while it
/// slides from position `from` to segment `to` of `n`. Pure; `t` is clamped, and a `from` that is
/// not a finite position inside the control (no previous thumb) starts on `to`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn thumb_position(from: f32, to: usize, t: f32, n: usize) -> f32 {
    let last = n.saturating_sub(1) as f32;
    let b = (to as f32).min(last);
    let a = if from.is_finite() {
        from.clamp(0.0, last)
    } else {
        b
    };
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    a + (b - a) * t
}

/// The thumb's left edge as a fraction of the track at progress `t` (see [`thumb_position`]).
/// Always within `0..=(n-1)/n`, however far out of range the inputs are.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn thumb_left(from: f32, to: usize, t: f32, n: usize) -> f32 {
    if n == 0 {
        return 0.0;
    }
    thumb_position(from, to, t, n) / n as f32
}

/// Which wash and label colour a segment paints in `state` (pure, so it is unit-tested). A
/// selected segment's own fill is the thumb, so it only paints a wash when pressed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SegmentLook {
    /// The wash over the track (or over the thumb when pressed).
    pub fill: Option<gpui::Hsla>,
    /// The glyph or label colour.
    pub foreground: gpui::Hsla,
}

/// The look of a segment.
#[must_use]
pub fn segment_look(colors: &Colors, selected: bool, state: VisualState) -> SegmentLook {
    match state {
        VisualState::Disabled => SegmentLook {
            fill: None,
            foreground: colors.text_disabled,
        },
        VisualState::Pressed => SegmentLook {
            fill: Some(colors.control_pressed),
            foreground: colors.text_primary,
        },
        VisualState::Hover if !selected => SegmentLook {
            fill: Some(colors.control_hover),
            foreground: colors.text_primary,
        },
        _ if selected => SegmentLook {
            fill: None,
            foreground: colors.text_primary,
        },
        _ => SegmentLook {
            fill: None,
            foreground: colors.text_secondary,
        },
    }
}

/// Where the thumb is coming from, kept between frames.
struct ThumbState {
    /// Where the current slide began, in segments (fractional if it interrupted another slide;
    /// not finite when there was no thumb).
    from: f32,
    to: usize,
    generation: usize,
    /// Where the thumb was last drawn, so a new slide starts from there instead of jumping.
    drawn: Rc<Cell<f32>>,
}

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A segmented control. `id` must be unique in the window; it is also the key of the forced-state
/// override for the whole control, and segment `i` is `"{id}-{i}"`.
#[derive(IntoElement)]
pub struct SegmentedControl {
    id: SharedString,
    label: SharedString,
    segments: Vec<Segment>,
    selected: usize,
    colors: Colors,
    disabled: bool,
    nav: Option<ToolbarNav>,
    fill: bool,
    on_change: Option<ChangeHandler>,
}

impl SegmentedControl {
    /// A control named `label` (its accessibility name) showing `segments`, with `selected` chosen.
    /// A `selected` past the end shows no thumb.
    #[must_use]
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        segments: Vec<Segment>,
        selected: usize,
        colors: Colors,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            segments,
            selected,
            colors,
            disabled: false,
            nav: None,
            fill: false,
            on_change: None,
        }
    }

    /// Stretches the control to the width of its container, as a form row does: the segments
    /// share it equally (`space.2` padding, a label that does not fit is cut with an ellipsis)
    /// instead of sizing to the widest label.
    #[must_use]
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Dims the whole control.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Makes the control one entry of a toolbar's roving focus.
    #[must_use]
    pub fn nav(mut self, nav: &ToolbarNav) -> Self {
        self.nav = Some(nav.clone());
        self
    }

    /// Called with the new index when the user picks a different segment (click, Space or
    /// Return on a focused segment, or an arrow, Home or End key).
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SegmentedControl {
    #[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = self.colors;
        let n = self.segments.len();
        let selected = self.selected;
        let group_forced = forced(cx, &self.id);
        let group_off = self.disabled || group_forced == Some(VisualState::Disabled);
        let seg_ids: Vec<SharedString> = (0..n)
            .map(|i| SharedString::from(format!("{}-{i}", self.id)))
            .collect();
        let enabled: Rc<Vec<bool>> = Rc::new(
            self.segments
                .iter()
                .map(|s| !group_off && !s.disabled)
                .collect(),
        );
        let handles: Rc<Vec<FocusHandle>> = Rc::new(
            seg_ids
                .iter()
                .map(|id| {
                    window
                        .use_keyed_state((id.clone(), 0usize), cx, |_, cx| cx.focus_handle())
                        .read(cx)
                        .clone()
                })
                .collect(),
        );

        // One Tab stop: the selected segment. In a toolbar the control is one roving entry whose
        // handle is that segment.
        let stop = stop_index(&enabled, selected);
        let group_id = self.id.clone();
        let tab_stop = match (&self.nav, stop) {
            (Some(nav), Some(s)) => {
                nav.register(&group_id, &handles[s]);
                if nav.current().is_none() {
                    nav.claim(&group_id, &handles[s], window, cx);
                }
                nav.current().as_ref() == Some(&group_id)
            }
            (Some(nav), None) => {
                // Nothing can hold the stop: release it with the focused segment's handle (so a
                // focus hand-over happens), or any handle if none is focused or there are none.
                let held = handles.iter().find(|h| h.is_focused(window)).cloned();
                let handle = match held.or_else(|| handles.first().cloned()) {
                    Some(h) => h,
                    None => window
                        .use_keyed_state(
                            (SharedString::from(format!("{group_id}-none")), 0usize),
                            cx,
                            |_, cx| cx.focus_handle(),
                        )
                        .read(cx)
                        .clone(),
                };
                nav.release(&group_id, &handle, window);
                false
            }
            (None, stop) => stop.is_some(),
        };

        // The ring goes around the whole control, for keyboard focus on any segment.
        let ring = group_forced == Some(VisualState::Focus)
            || (0..n).any(|i| forced(cx, &seg_ids[i]) == Some(VisualState::Focus))
            || (!group_off
                && window.last_input_was_keyboard()
                && handles.iter().any(|h| h.is_focused(window)));

        // The thumb slides from where it was last drawn to the new segment.
        let thumb_state = window.use_keyed_state(
            (SharedString::from(format!("{}-thumb", self.id)), 0usize),
            cx,
            |_, _| ThumbState {
                from: f32::NAN,
                to: selected,
                generation: 0,
                drawn: Rc::new(Cell::new(f32::NAN)),
            },
        );
        let (from, generation, drawn) = thumb_state.update(cx, |s, _| {
            if s.to != selected {
                s.from = s.drawn.get();
                s.to = selected;
                s.generation += 1;
            }
            (s.from, s.generation, Rc::clone(&s.drawn))
        });
        let duration = cx.motion_base();
        let slide = !duration.is_zero()
            && selected < n
            && from.is_finite()
            && (from - selected as f32).abs() > 0.001;
        let rects = cx.try_global::<HitRects>().cloned();
        let on_change = self.on_change;
        let nav = self.nav;
        let fill = self.fill;

        let drawn_in_thumb = Rc::clone(&drawn);
        let thumb = (selected < n).then(|| {
            let drawn = drawn_in_thumb;
            // A dimmed control keeps its thumb, but fainter and without a shadow.
            let fill = if group_off {
                c.control_selected.opacity(0.6)
            } else {
                c.control_selected
            };
            let base = div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(1.0 / n.max(1) as f32))
                .rounded(px(tokens::RADIUS_SEGMENT_THUMB))
                .bg(fill)
                // A GPUI shadow is painted under the whole box, so under a translucent fill (the
                // dark thumb, 18 % white) it would darken the thumb below the track. Only an
                // opaque thumb (light) casts `elevation.1`; the dark thumb is separated by its
                // lift over the track.
                .when(!group_off && c.control_selected.a >= 0.99, |d| {
                    d.shadow(theme::shadows(&c, tokens::ELEVATION_1))
                })
                .when_some(rects.clone(), |d, rects| {
                    d.child(recorder(rects, format!("{}:thumb", self.id)))
                });
            if slide {
                let id =
                    ElementId::NamedInteger(format!("{}-slide", self.id).into(), generation as u64);
                drawn.set(thumb_position(from, selected, 0.0, n));
                base.left(relative(thumb_left(from, selected, 0.0, n)))
                    .with_animation(
                        id,
                        gpui::Animation::new(duration).with_easing(ease_out),
                        move |d, t| {
                            drawn.set(thumb_position(from, selected, t, n));
                            d.left(relative(thumb_left(from, selected, t, n)))
                        },
                    )
                    .into_any_element()
            } else {
                drawn.set(thumb_position(selected as f32, selected, 1.0, n));
                base.left(relative(thumb_left(selected as f32, selected, 1.0, n)))
                    .into_any_element()
            }
        });
        if thumb.is_none() {
            drawn.set(f32::NAN);
        }

        let segments = self.segments.into_iter().enumerate().map(|(i, seg)| {
            let id = seg_ids[i].clone();
            let is_selected = i == selected;
            let off = !enabled.get(i).copied().unwrap_or(false);
            let forced_state = forced(cx, &id);
            let state = match forced_state {
                Some(VisualState::Focus) | None if off => VisualState::Disabled,
                Some(VisualState::Focus) | None => VisualState::Rest,
                Some(s) => s,
            };
            let rest = segment_look(&c, is_selected, state);
            let hover = segment_look(&c, is_selected, VisualState::Hover);
            let pressed = segment_look(&c, is_selected, VisualState::Pressed);
            let inert = forced_state.is_some() || off;
            let handle = handles[i].clone();
            let holds_stop = tab_stop && stop == Some(i);
            let label = seg.label.clone();
            let tooltip_label = seg.label.clone();
            let click_nav = nav.clone().filter(|_| !off);
            let click_group = group_id.clone();
            let click_handle = handle.clone();
            let click_handles = Rc::clone(&handles);
            let key_nav = nav.clone();
            let key_group = group_id.clone();
            let key_handles = Rc::clone(&handles);
            let key_enabled = Rc::clone(&enabled);
            let key_change = on_change.clone();
            let activate = on_change.clone();
            let key = id.to_string();
            let rects = rects.clone();
            let has_glyph = seg.glyph.is_some();

            div()
                .id(id)
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_selected(is_selected)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(n)
                .aria_toggled(if is_selected {
                    gpui::accesskit::Toggled::True
                } else {
                    gpui::accesskit::Toggled::False
                })
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .min_w(px(tokens::SIZE_CONTROL_REGULAR))
                .h(px(tokens::SIZE_CONTROL_REGULAR))
                .when(!has_glyph, |d| {
                    d.px(px(if fill {
                        tokens::SPACE_2
                    } else {
                        tokens::SPACE_3
                    }))
                })
                .when(fill, |d| {
                    d.min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                })
                .rounded(px(tokens::RADIUS_SEGMENT_THUMB))
                .text_color(rest.foreground)
                .type_step(tokens::TYPE_BODY)
                .when_some(rest.fill, Styled::bg)
                .when(!off, |d| {
                    d.track_focus(&handle.tab_stop(holds_stop)).cursor_pointer()
                })
                .when(!inert, |d| {
                    d.hover(|s| {
                        let s = s.text_color(hover.foreground);
                        match hover.fill {
                            Some(f) => s.bg(f),
                            None => s,
                        }
                    })
                    .active(|s| {
                        let s = s.text_color(pressed.foreground);
                        match pressed.fill {
                            Some(f) => s.bg(f),
                            None => s,
                        }
                    })
                })
                // As on the toolbar's buttons, a click does not take keyboard focus when the
                // control sits in a toolbar (it moves the toolbar's Tab stop). Elsewhere it
                // focuses the segment, so the arrows work straight away.
                .when(!off, |d| {
                    d.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        window.prevent_default();
                        if let Some(nav) = &click_nav {
                            nav.set_current(&click_group);
                            // A click while a segment holds keyboard focus moves that focus to
                            // the clicked one; otherwise (macOS toolbars) it takes none.
                            if click_handles.iter().any(|h| h.is_focused(window)) {
                                window.focus(&click_handle, cx);
                            }
                        } else {
                            window.focus(&click_handle, cx);
                        }
                        window.refresh();
                    })
                    .on_click(move |_, window, cx| {
                        if i != selected
                            && let Some(change) = &activate
                        {
                            change(i, window, cx);
                        }
                    })
                    .on_key_down(move |event, window, cx| {
                        let ks = &event.keystroke;
                        if ks.modifiers.modified() {
                            return;
                        }
                        let Some(mv) = Move::from_key(ks.key.as_str()) else {
                            return;
                        };
                        if let Some(to) = step(&key_enabled, i, mv) {
                            if let Some(h) = key_handles.get(to) {
                                window.focus(h, cx);
                            }
                            if to != selected
                                && let Some(change) = &key_change
                            {
                                change(to, window, cx);
                            }
                            window.refresh();
                            cx.stop_propagation();
                            return;
                        }
                        // At an end, inside a toolbar: hand focus to the neighbouring button.
                        let dir = match ks.key.as_str() {
                            "left" => -1,
                            "right" => 1,
                            _ => return,
                        };
                        if let Some(nav) = &key_nav
                            && let Some((next, handle)) = nav.neighbour(&key_group, dir)
                        {
                            nav.set_current(&next);
                            window.focus(&handle, cx);
                            window.refresh();
                            cx.stop_propagation();
                        }
                    })
                })
                .tooltip(move |window, cx| {
                    widgets::tooltip(c, tooltip_label.clone(), None, None, window, cx)
                })
                .when_some(rects, |d, rects| d.child(recorder(rects, key)))
                .map(|d| match seg.glyph {
                    Some(g) => d.child(widgets::glyph(g, tokens::ICON_SIZE)),
                    None => d.child(seg.label),
                })
        });

        // The cells are equal columns (the widest content sets the width), the thumb a fraction.
        let cells = div()
            .relative()
            .when(fill, Styled::w_full)
            .grid()
            .grid_cols(u16::try_from(n.max(1)).unwrap_or(u16::MAX))
            .children(thumb)
            .children(segments);

        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .aria_orientation(gpui::accesskit::Orientation::Horizontal)
            .relative()
            .when(fill, Styled::w_full)
            .when(!fill, Styled::flex_none)
            .p(px(tokens::SPACE_0_5))
            .rounded(px(tokens::RADIUS_SEGMENT_TRACK))
            .bg(c.control_fill)
            .child(cells)
            .when(ring, |d| {
                d.child(button_focus_ring(&c, tokens::RADIUS_SEGMENT_TRACK))
            })
    }
}

/// `motion.base` easing: ease-out (cubic).
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// An invisible overlay that records the parent's bounds for layout tests.
fn recorder(rects: HitRects, key: String) -> impl IntoElement {
    canvas(
        move |b, _, _| {
            rects.0.borrow_mut().insert(key.clone(), b);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}
