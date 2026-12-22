//! Toasts (design-system.md section 10.10; task 2.29): a stack of up to three transient messages
//! at the bottom-centre of the viewport area, oldest on top and newest at the bottom.
//!
//! **Own component, not the `gpui-component` notification.** The stock one is a good popup, but
//! it keeps its queue inside `Root`, while cadApp's toasts come from an owner-fed queue
//! (`AppState::notify`, which also takes settings notices and geometry failures) with its own
//! rules: the 2.16 eviction order (the oldest toast that is not on screen goes first, Info before
//! Error), errors that stay until dismissed, a waiting error that jumps the waiting line, and an
//! identical message posted again that restarts one toast instead of stacking a second. The
//! message is announced through `LiveRegion` (ADR 0010). A toast is a card, an icon, a message
//! and two buttons, so drawing it from tokens costs less than bending the stock one to that
//! queue.
//!
//! - **Fed, not owning.** `cad-app` owns the [`ToastQueue`](crate::model::ToastQueue) and
//!   calls [`ToastStack::set_toasts`] with its [`shown`](crate::model::ToastQueue::shown)
//!   prefix on every frame; the stack asks for a dismissal with [`ToastEvent::Dismiss`] (timer,
//!   close button) and the owner removes the toast from the queue.
//! - **Timers.** A toast that is not an error dismisses itself after
//!   [`AUTO_DISMISS`](crate::model::AUTO_DISMISS) on screen; an error stays until closed.
//!   Hovering a toast, or keyboard focus inside it, pauses its timer; leaving or blurring
//!   restarts the full time (so a toast you were reading never vanishes at the moment you look
//!   away). A repeat of the same message restarts the time too.
//! - **Look.** `surface.overlay`, `radius.popover`, `elevation.2`, a 1 px `border.hairline`, a
//!   16 pt glyph in the kind's status colour (a different shape per kind, so colour is never
//!   alone), `body` message in `text.primary`, an optional action in `accent.text`, and a close
//!   button. Every card occludes the mouse, so a press or scroll on a toast never reaches the
//!   viewport under it.
//! - **Motion.** In: fade plus a 4 pt rise over `motion.base`; out: fade over `motion.fast`
//!   (exits are quicker than entrances). A leaving card keeps its slot and its size until the
//!   fade ends. Both are instant under Reduce Motion. The progress is read from a clock in
//!   `render` rather than from `with_animation`, so the element path (and with it the live
//!   region's accessibility node) is the same from first frame to last: a toast is announced
//!   once.
//! - **Focus.** A toast never takes keyboard focus on its own: a press on its buttons does not
//!   focus them. The buttons are Tab stops while the toast is visible (Tab reaches them last,
//!   after the shell). When a toast that holds focus goes, focus returns to what had it before,
//!   or to the owner's fallback ([`ToastStack::set_restore_focus`], the viewport).
//! - **Accessibility.** The message is a live region (polite; assertive for an error), the glyph
//!   is an image named for the kind ("Error"), the close button is "Dismiss", and the stack is a
//!   group named "Notifications". A fading card has no roles, so nothing is announced twice.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{
    App, Context, EventEmitter, FocusHandle, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Task, WeakFocusHandle, Window, div, prelude::FluentBuilder as _, px,
};

use crate::debug_states::{VisualState, forced};
use crate::model::{ShownToast, Toast, ToastId, ToastKind};
use crate::motion::MotionExt as _;
use crate::theme::{self, Colors, TypeStyle as _};
use crate::tokens;
use crate::toolbar::button_focus_ring;
use crate::widgets::{self, Glyph};

/// A colour.
type Tint = gpui::Hsla;

/// Width of a toast card.
pub const WIDTH: f32 = 360.0;
/// Gap between the bottom of the viewport area and the lowest toast.
pub const BOTTOM_MARGIN: f32 = tokens::SPACE_4;
/// How far a toast rises while it fades in.
const RISE: f32 = 4.0;
/// How far an action button's box reaches past its label's line (so the card's padding below an
/// action matches the padding above the message).
const ACTION_OVERHANG: f32 = (tokens::SIZE_CONTROL_REGULAR - tokens::TYPE_BODY_EMPHASIS.line) / 2.0;
/// The accessible name of the close button.
pub const CLOSE_LABEL: &str = "Dismiss";
/// The accessible name of the stack.
pub const STACK_LABEL: &str = "Notifications";

/// What the stack asks its owner to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastEvent {
    /// Remove this toast from the queue: its time ran out or the user closed it.
    Dismiss(ToastId),
    /// The user pressed the toast's action.
    Action(ToastId),
}

/// The glyph of a kind.
#[must_use]
pub const fn glyph_of(kind: ToastKind) -> Glyph {
    match kind {
        ToastKind::Info => Glyph::Info,
        ToastKind::Success => Glyph::Success,
        ToastKind::Warning => Glyph::Warning,
        ToastKind::Error => Glyph::Failure,
    }
}

/// The status colour of a kind's glyph.
#[must_use]
pub fn tint_of(c: &Colors, kind: ToastKind) -> Tint {
    match kind {
        ToastKind::Info => c.status_info,
        ToastKind::Success => c.status_success,
        ToastKind::Warning => c.status_warning,
        ToastKind::Error => c.status_danger,
    }
}

/// The element id of a toast's close button, which is also the key of its forced-state override.
#[must_use]
pub fn close_id(id: ToastId) -> SharedString {
    SharedString::from(format!("toast-close-{}", id.get()))
}

/// The element id of a toast's action button (also its forced-state key).
#[must_use]
pub fn action_id(id: ToastId) -> SharedString {
    SharedString::from(format!("toast-action-{}", id.get()))
}

/// The element id of a toast card (also the prefix of its hover forced-state key).
#[must_use]
pub fn card_id(id: ToastId) -> SharedString {
    SharedString::from(format!("toast-{}", id.get()))
}

struct Handles {
    close: FocusHandle,
    action: FocusHandle,
}

impl Handles {
    fn holds_focus(&self, window: &Window) -> bool {
        self.close.is_focused(window) || self.action.is_focused(window)
    }
}

/// One toast's place in the stack, kept while it fades out.
struct Slot {
    shown: ShownToast,
    /// When its entrance began; `None` when it had none (Reduce Motion).
    entered: Option<Instant>,
    /// When it started to leave; `None` while it is on screen.
    left: Option<Instant>,
}

/// The toast stack view. Give it the toasts on screen with [`ToastStack::set_toasts`]; it emits
/// [`ToastEvent`]s.
pub struct ToastStack {
    colors: Colors,
    /// On-screen toasts first-come order, plus leaving ones in their old places.
    slots: Vec<Slot>,
    timers: HashMap<ToastId, Task<()>>,
    exits: HashMap<ToastId, Task<()>>,
    hovered: HashSet<ToastId>,
    focused: HashSet<ToastId>,
    handles: HashMap<ToastId, Handles>,
    /// Where focus goes when a toast that held it goes, if nothing better is known.
    restore: Option<FocusHandle>,
    /// What had focus the last time no toast did.
    outside_focus: Option<WeakFocusHandle>,
    /// The focus handles the toasts had last frame (a handle that just went may still hold
    /// focus for one frame, which is how a lost focus is recognised).
    last_handles: Vec<FocusHandle>,
}

impl EventEmitter<ToastEvent> for ToastStack {}

impl ToastStack {
    /// An empty stack.
    #[must_use]
    pub fn new(colors: Colors) -> Self {
        Self {
            colors,
            slots: Vec::new(),
            timers: HashMap::new(),
            exits: HashMap::new(),
            hovered: HashSet::new(),
            focused: HashSet::new(),
            handles: HashMap::new(),
            restore: None,
            outside_focus: None,
            last_handles: Vec::new(),
        }
    }

    /// Where focus goes when a toast that held it is dismissed and the previous holder is gone
    /// (the owner passes the viewport's handle).
    pub fn set_restore_focus(&mut self, handle: FocusHandle) {
        self.restore = Some(handle);
    }

    /// Shows `items` (the owner's [`shown`](crate::model::ToastQueue::shown) prefix, oldest
    /// first). Toasts that appeared start their timers; a repeated message restarts its timer;
    /// toasts that went fade out where they were. Cheap when nothing changed.
    pub fn set_toasts(&mut self, items: Vec<ShownToast>, colors: Colors, cx: &mut Context<Self>) {
        let themed = self.colors != colors;
        self.colors = colors;
        let unchanged = {
            let live: Vec<_> = self.on_screen().map(|s| &s.shown).collect();
            live.len() == items.len() && live.iter().zip(&items).all(|(a, b)| *a == b)
        };
        if unchanged {
            if themed {
                cx.notify();
            }
            return;
        }
        let now = Instant::now();
        let fade = cx.motion_fast();
        // Toasts that went.
        let gone: Vec<ToastId> = self
            .on_screen()
            .map(|s| s.shown.id)
            .filter(|id| !items.iter().any(|i| i.id == *id))
            .collect();
        for id in gone {
            self.timers.remove(&id);
            self.hovered.remove(&id);
            self.focused.remove(&id);
            if fade.is_zero() {
                self.handles.remove(&id);
                self.slots.retain(|s| s.shown.id != id);
            } else {
                for slot in self.slots.iter_mut().filter(|s| s.shown.id == id) {
                    slot.left = Some(now);
                }
                self.start_exit(id, fade, cx);
            }
        }
        // Toasts that came, or came again.
        for item in items {
            let id = item.id;
            if let Some(slot) = self
                .slots
                .iter_mut()
                .find(|s| s.shown.id == id && s.left.is_none())
            {
                if slot.shown.revision == item.revision {
                    slot.shown = item;
                } else {
                    slot.shown = item.clone();
                    self.timers.remove(&id);
                    self.start_timer(id, &item.toast, cx);
                }
                continue;
            }
            self.exits.remove(&id);
            self.slots.retain(|s| s.shown.id != id);
            self.start_timer(id, &item.toast, cx);
            self.slots.push(Slot {
                shown: item,
                entered: (!cx.motion_base().is_zero()).then_some(now),
                left: None,
            });
        }
        cx.notify();
    }

    fn on_screen(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter().filter(|s| s.left.is_none())
    }

    /// The toasts on screen, oldest first.
    #[must_use]
    pub fn items(&self) -> Vec<&Toast> {
        self.on_screen().map(|s| &s.shown.toast).collect()
    }

    /// How many toasts are fading out.
    #[must_use]
    pub fn leaving_count(&self) -> usize {
        self.slots.iter().filter(|s| s.left.is_some()).count()
    }

    /// Whether `id` has a running auto-dismiss timer.
    #[must_use]
    pub fn has_timer(&self, id: ToastId) -> bool {
        self.timers.contains_key(&id)
    }

    fn toast_of(&self, id: ToastId) -> Option<Toast> {
        self.on_screen()
            .find(|s| s.shown.id == id)
            .map(|s| s.shown.toast.clone())
    }

    /// The pointer entered or left a toast. Entering pauses its timer; leaving restarts the full
    /// time (unless focus is inside it). Also the hook tests use instead of a real pointer.
    pub fn set_hovered(&mut self, id: ToastId, hovered: bool, cx: &mut Context<Self>) {
        let Some(toast) = self.toast_of(id) else {
            return;
        };
        if hovered {
            if self.hovered.insert(id) {
                self.timers.remove(&id);
            }
        } else if self.hovered.remove(&id) {
            self.start_timer(id, &toast, cx);
        }
    }

    /// Keyboard focus entered or left a toast's buttons: the same pause and restart as hover.
    fn set_focused(&mut self, id: ToastId, focused: bool, cx: &mut Context<Self>) {
        let Some(toast) = self.toast_of(id) else {
            return;
        };
        if focused {
            if self.focused.insert(id) {
                self.timers.remove(&id);
            }
        } else if self.focused.remove(&id) {
            self.start_timer(id, &toast, cx);
        }
    }

    /// Whether the pointer is over `id`.
    #[must_use]
    pub fn is_hovered(&self, id: ToastId) -> bool {
        self.hovered.contains(&id)
    }

    /// Whether keyboard focus is inside `id`.
    #[must_use]
    pub fn is_focused(&self, id: ToastId) -> bool {
        self.focused.contains(&id)
    }

    /// Asks the owner to dismiss `id` (the close button).
    pub fn dismiss(&mut self, id: ToastId, cx: &mut Context<Self>) {
        self.timers.remove(&id);
        cx.emit(ToastEvent::Dismiss(id));
    }

    /// Reports the action of `id` (the action button).
    pub fn activate(&mut self, id: ToastId, cx: &mut Context<Self>) {
        cx.emit(ToastEvent::Action(id));
    }

    fn start_timer(&mut self, id: ToastId, toast: &Toast, cx: &mut Context<Self>) {
        let Some(after) = toast.auto_dismiss() else {
            return;
        };
        if self.hovered.contains(&id) || self.focused.contains(&id) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |stack, cx| {
                stack.timers.remove(&id);
                cx.emit(ToastEvent::Dismiss(id));
            })
            .ok();
        });
        self.timers.insert(id, task);
    }

    fn start_exit(&mut self, id: ToastId, fade: Duration, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(fade).await;
            this.update(cx, |stack, cx| {
                stack.slots.retain(|s| s.shown.id != id || s.left.is_none());
                stack.handles.remove(&id);
                stack.exits.remove(&id);
                cx.notify();
            })
            .ok();
        });
        self.exits.insert(id, task);
    }

    fn ensure_handles(&mut self, id: ToastId, cx: &mut Context<Self>) {
        if self.handles.contains_key(&id) {
            return;
        }
        let close = cx.focus_handle();
        let action = cx.focus_handle();
        self.handles.insert(id, Handles { close, action });
    }

    /// Keeps focus from falling to nothing when a toast that held it goes: back to what had it
    /// before, or to the owner's fallback.
    fn keep_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Focus entering or leaving a toast pauses or restarts its timer. It is read here, once
        // a frame, because a focus change always redraws and this is where the handles are.
        let now: Vec<(ToastId, bool)> = self
            .handles
            .iter()
            .map(|(id, h)| (*id, h.holds_focus(window)))
            .collect();
        for (id, holds) in now {
            if holds != self.focused.contains(&id) {
                self.set_focused(id, holds, cx);
            }
        }
        let inside = self.handles.values().any(|h| h.holds_focus(window));
        let held_by_a_gone_toast = !inside
            && window
                .focused(cx)
                .is_some_and(|h| self.last_handles.contains(&h));
        if held_by_a_gone_toast {
            let target = self
                .outside_focus
                .as_ref()
                .and_then(WeakFocusHandle::upgrade)
                .or_else(|| self.restore.clone());
            // Moved after this frame, not during it: a focus change made while drawing is only
            // painted (the ring) on the next input. If the previous holder is gone (its owner
            // dropped the handle, as a closed palette does) the viewport takes it.
            if let Some(target) = target {
                cx.defer_in(window, move |_, window, cx| window.focus(&target, cx));
            }
        }
        if !inside {
            self.outside_focus = window.focused(cx).map(|h| h.downgrade());
        }
        self.last_handles = self
            .handles
            .values()
            .flat_map(|h| [h.close.clone(), h.action.clone()])
            .collect();
    }
}

/// How the pointer-state of a small button paints (pure).
fn wash(c: &Colors, state: VisualState) -> Option<Tint> {
    match state {
        VisualState::Hover => Some(c.control_hover),
        VisualState::Pressed => Some(c.control_pressed),
        _ => None,
    }
}

/// Progress `0..=1` of something that started at `since` and takes `over`; 1 when it is instant.
fn progress(since: Instant, over: Duration, now: Instant) -> f32 {
    if over.is_zero() {
        return 1.0;
    }
    (now.saturating_duration_since(since).as_secs_f32() / over.as_secs_f32()).clamp(0.0, 1.0)
}

impl Render for ToastStack {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let fade_in = cx.motion_base();
        let fade_out = cx.motion_fast();
        let now = Instant::now();
        let live: Vec<ToastId> = self.on_screen().map(|s| s.shown.id).collect();
        for id in live {
            self.ensure_handles(id, cx);
        }
        self.keep_focus(window, cx);
        let mut cards = Vec::new();
        let mut animating = false;
        let slots: Vec<(ShownToast, Option<Instant>, Option<Instant>)> = self
            .slots
            .iter()
            .map(|s| (s.shown.clone(), s.entered, s.left))
            .collect();
        for (shown, entered, left) in slots {
            let id = shown.id;
            let (enter, opacity) = match left {
                None => {
                    let t = entered.map_or(1.0, |at| ease_out(progress(at, fade_in, now)));
                    (t, t)
                }
                Some(at) => (1.0, 1.0 - ease_out(progress(at, fade_out, now))),
            };
            animating |= enter < 1.0 || (left.is_some() && opacity > 0.0);
            let handles = left
                .is_none()
                .then(|| self.handles.get(&id))
                .flatten()
                .map(|h| (h.close.clone(), h.action.clone()));
            let live = handles.is_some();
            let mut card = toast_card(&c, id, &shown.toast, shown.revision, handles, window, cx);
            if live {
                card = card.on_hover(cx.listener(move |stack, hovered: &bool, _, cx| {
                    stack.set_hovered(id, *hovered, cx);
                }));
            }
            // One keyed wrapper per toast for its whole life, whatever it is doing, so the
            // elements under it keep their paths (and the live region its node).
            cards.push(
                div()
                    .id(SharedString::from(format!("toast-slot-{}", id.get())))
                    .relative()
                    .top(px(RISE * (1.0 - enter)))
                    .opacity(opacity)
                    .child(card)
                    .into_any_element(),
            );
        }
        if animating {
            window.request_animation_frame();
        }
        let any = !cards.is_empty();
        div()
            .id("toast-stack")
            .when(any, |d| {
                d.role(Role::Group)
                    .aria_label(SharedString::from(STACK_LABEL))
            })
            .flex()
            .flex_col()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .children(cards)
    }
}

/// `motion.base` easing: ease-out (cubic), as the switch.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// One toast card. `handles` is `None` for a card that is fading out: it is laid out exactly as
/// before but has no roles, focus or handlers, so it neither announces nor takes input (it still
/// occludes the pointer until it is gone).
fn toast_card(
    c: &Colors,
    id: ToastId,
    toast: &Toast,
    revision: u32,
    handles: Option<(FocusHandle, FocusHandle)>,
    window: &mut Window,
    cx: &mut Context<ToastStack>,
) -> gpui::Stateful<gpui::Div> {
    let c = *c;
    let live = handles.is_some();
    let kind = toast.kind;
    let tint = tint_of(&c, kind);
    let icon = div()
        .id(SharedString::from(format!("toast-icon-{}", id.get())))
        .when(live, |d| {
            d.role(Role::Image)
                .aria_label(SharedString::from(kind.word()))
        })
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        // Centre the glyph on the first line of text (18 pt line height).
        .h(px(tokens::TYPE_BODY.line))
        .text_color(tint)
        .child(widgets::glyph(glyph_of(kind), tokens::ICON_SIZE));

    // The region keeps its id and its place in the tree for the toast's whole life, so a fading
    // card is not announced again.
    let message = widgets::live_region(
        // The revision is in the id: the same message posted again is a new node, which the
        // screen reader announces again (a repeated error is not silent).
        SharedString::from(format!("toast-message-{}-{revision}", id.get())),
        SharedString::from(toast.message.clone()),
        kind.assertive(),
    )
    .type_step(tokens::TYPE_BODY)
    .line_height(px(tokens::TYPE_BODY.line))
    .text_color(c.text_primary)
    .min_w_0();

    let (close_focus, action_focus) = handles.unzip();
    let mut body = div().flex().flex_col().flex_1().min_w_0().child(message);
    if let Some(label) = toast.action.clone() {
        body = body.child(
            div()
                .mt(px(tokens::SPACE_1))
                .mb(px(-ACTION_OVERHANG))
                .flex()
                .child(action_button(
                    &c,
                    id,
                    label,
                    toast.message.clone(),
                    action_focus.as_ref(),
                    window,
                    cx,
                )),
        );
    }
    let close = close_button(
        &c,
        id,
        toast.message.clone(),
        close_focus.as_ref(),
        window,
        cx,
    );

    div()
        .id(card_id(id))
        // Nothing under a card hears the pointer: not a press (which would focus the viewport),
        // not a scroll (which would orbit it).
        .occlude()
        .w(px(WIDTH))
        .max_w_full()
        .flex()
        .items_start()
        .gap(px(tokens::SPACE_3))
        .p(px(tokens::SPACE_3))
        .bg(c.surface_overlay)
        .border(crate::popover::hairline(window))
        .border_color(c.border_hairline)
        .rounded(px(tokens::RADIUS_POPOVER))
        .shadow(theme::shadows(&c, tokens::ELEVATION_2))
        .child(icon)
        .child(body)
        .child(close)
}

/// A press never takes keyboard focus: a toast must not steal it from the viewport or a field.
fn no_focus_on_press(_: &gpui::MouseDownEvent, window: &mut Window, _: &mut App) {
    window.prevent_default();
}

fn close_button(
    c: &Colors,
    id: ToastId,
    message: String,
    focus: Option<&FocusHandle>,
    window: &mut Window,
    cx: &mut Context<ToastStack>,
) -> gpui::Stateful<gpui::Div> {
    let c = *c;
    let key = close_id(id);
    let forced_state = forced(cx, &key);
    let live = focus.is_some();
    let ring = live
        && (forced_state == Some(VisualState::Focus)
            || focus.is_some_and(|f| f.is_focused(window) && window.last_input_was_keyboard()));
    let rest = wash(&c, forced_state.unwrap_or(VisualState::Rest));
    let hover = wash(&c, VisualState::Hover);
    let pressed = wash(&c, VisualState::Pressed);
    let inert = forced_state.is_some();
    let selector = key.to_string();
    div()
        .debug_selector(move || selector)
        .id(key)
        .when(live, |d| {
            d.role(Role::Button)
                .aria_label(SharedString::from(CLOSE_LABEL))
                // Which toast: several can be on screen, each with a "Dismiss".
                .aria_description(message)
        })
        .relative()
        .flex_none()
        .size(px(tokens::SIZE_CONTROL_REGULAR))
        // Pull the 28 pt target into the card's padding so the glyph lines up with the text.
        .mt(px(
            -(tokens::SIZE_CONTROL_REGULAR - tokens::TYPE_BODY.line) / 2.0
        ))
        .mr(px(-(tokens::SIZE_CONTROL_REGULAR - tokens::ICON_SIZE) / 2.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(tokens::RADIUS_CONTROL))
        .text_color(c.text_secondary)
        .when_some(rest, gpui::Styled::bg)
        .when_some(focus.filter(|_| live), |d, focus| {
            d.cursor_pointer()
                .track_focus(&focus.clone().tab_stop(true))
                .on_mouse_down(MouseButton::Left, no_focus_on_press)
                .when(!inert, |d| {
                    d.hover(|s| s.bg(hover.unwrap_or_default()))
                        .active(|s| s.bg(pressed.unwrap_or_default()))
                })
                .on_click(cx.listener(move |stack, _, _, cx| stack.dismiss(id, cx)))
        })
        .child(widgets::glyph(Glyph::Close, tokens::ICON_SIZE))
        .when(ring, |d| {
            d.child(button_focus_ring(&c, tokens::RADIUS_CONTROL))
        })
}

fn action_button(
    c: &Colors,
    id: ToastId,
    label: String,
    message: String,
    focus: Option<&FocusHandle>,
    window: &mut Window,
    cx: &mut Context<ToastStack>,
) -> gpui::Stateful<gpui::Div> {
    let c = *c;
    let key = action_id(id);
    let forced_state = forced(cx, &key);
    let live = focus.is_some();
    let ring = live
        && (forced_state == Some(VisualState::Focus)
            || focus.is_some_and(|f| f.is_focused(window) && window.last_input_was_keyboard()));
    let rest = wash(&c, forced_state.unwrap_or(VisualState::Rest));
    let hover = wash(&c, VisualState::Hover);
    let pressed = wash(&c, VisualState::Pressed);
    let inert = forced_state.is_some();
    let name = SharedString::from(label);
    let selector = key.to_string();
    div()
        .debug_selector(move || selector)
        .id(key)
        .when(live, |d| {
            // Which toast: two can each offer "Undo".
            d.role(Role::Button)
                .aria_label(name.clone())
                .aria_description(SharedString::from(message))
        })
        .relative()
        .flex_none()
        .h(px(tokens::SIZE_CONTROL_REGULAR))
        // Align the label's left edge with the message text.
        .ml(px(-tokens::SPACE_2))
        .px(px(tokens::SPACE_2))
        .flex()
        .items_center()
        .rounded(px(tokens::RADIUS_CONTROL))
        .type_step(tokens::TYPE_BODY_EMPHASIS)
        .text_color(c.accent_text)
        .when_some(rest, gpui::Styled::bg)
        .when_some(focus.filter(|_| live), |d, focus| {
            d.cursor_pointer()
                .track_focus(&focus.clone().tab_stop(true))
                .on_mouse_down(MouseButton::Left, no_focus_on_press)
                .when(!inert, |d| {
                    d.hover(|s| s.bg(hover.unwrap_or_default()))
                        .active(|s| s.bg(pressed.unwrap_or_default()))
                })
                .on_click(cx.listener(move |stack, _, _, cx| stack.activate(id, cx)))
        })
        .child(name)
        .when(ring, |d| {
            d.child(button_focus_ring(&c, tokens::RADIUS_CONTROL))
        })
}

/// How long the exit fade takes (for tests that wait it out).
#[must_use]
pub fn exit_duration() -> Duration {
    Duration::from_millis(u64::from(tokens::MOTION_FAST_MS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_runs_from_zero_to_one_and_is_instant_for_a_zero_duration() {
        let t0 = Instant::now();
        let d = Duration::from_millis(100);
        assert!(progress(t0, d, t0).abs() < 1e-6);
        assert!((progress(t0, d, t0 + d / 2) - 0.5).abs() < 1e-3);
        assert!((progress(t0, d, t0 + d * 3) - 1.0).abs() < 1e-6);
        assert!((progress(t0, Duration::ZERO, t0) - 1.0).abs() < 1e-6);
    }
}
