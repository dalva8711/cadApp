//! Toast tests (task 2.29): goldens for each kind (and an action, a long message, a stack and
//! the close button's states) in both themes; auto-dismiss, error persistence, hover pause and
//! the waiting queue on the executor's clock; the close button and the action; the live region,
//! roles and names in the accessibility tree; and that a toast never takes keyboard focus.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test toast`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::needless_pass_by_value,
    clippy::type_complexity
)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use cad_ui::model::{AUTO_DISMISS, MAX_VISIBLE, Toast, ToastId, ToastKind, ToastQueue};
use cad_ui::theme::{self, Colors};
use cad_ui::toast::{self, ToastEvent, ToastStack};
use cad_ui::tokens::Material;
use cad_ui::widgets;
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Subscription, TestAppContext, VisualTestContext, Window, div,
    prelude::FluentBuilder as _, px, size,
};
use support::{
    Scheme,
    a11y::{self},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
};

type Events = Rc<RefCell<Vec<ToastEvent>>>;

/// The owner: a queue it feeds the stack from, removing toasts when the stack asks.
struct Host {
    stack: Entity<ToastStack>,
    /// A focusable element standing for the viewport (set by tests that need one).
    base: Option<gpui::FocusHandle>,
    /// Whether `base` had focus when the last frame was drawn.
    base_focused_at_draw: Rc<std::cell::Cell<bool>>,
    queue: ToastQueue,
    colors: Colors,
    _subscription: Subscription,
}

impl Host {
    fn new(scheme: Scheme, events: Events, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dark = scheme == Scheme::Dark;
        theme::apply_theme(dark, Material::Opaque, window, cx);
        let colors = theme::colors(dark, Material::Opaque);
        let stack = cx.new(|_| ToastStack::new(colors));
        let log = Rc::clone(&events);
        let subscription = cx.subscribe(&stack, move |this, _, event: &ToastEvent, cx| {
            log.borrow_mut().push(*event);
            if let ToastEvent::Dismiss(id) = event {
                this.queue.dismiss(*id);
                this.sync(cx);
            }
        });
        Self {
            stack,
            base: None,
            base_focused_at_draw: Rc::default(),
            queue: ToastQueue::default(),
            colors,
            _subscription: subscription,
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let visible = self.queue.shown();
        let colors = self.colors;
        self.stack
            .update(cx, |s, cx| s.set_toasts(visible, colors, cx));
    }

    fn push(&mut self, toast: Toast, cx: &mut Context<Self>) -> ToastId {
        let id = self.queue.push(toast);
        self.sync(cx);
        id
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if let Some(base) = &self.base {
            self.base_focused_at_draw.set(base.is_focused(window));
        }
        // Bottom-centre of a viewport-coloured area, as the workspace places it.
        div()
            .size_full()
            .bg(self.colors.surface_viewport)
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .pb(px(toast::BOTTOM_MARGIN))
            .when_some(self.base.clone(), |d, base| {
                d.child(
                    div()
                        .id("base")
                        .size(px(4.0))
                        .track_focus(&base.tab_stop(true)),
                )
            })
            .child(self.stack.clone())
    }
}

fn init(cx: &mut gpui::App, _: Scheme) {
    widgets::init(cx);
    // The fade is frame-timed; goldens take the instant path.
    cx.set_reduce_motion(true);
}

fn golden_of(
    name: &str,
    size: (f32, f32),
    toasts: fn() -> Vec<Toast>,
    tweak: fn(&mut Window, &mut gpui::App),
) {
    golden::assert_golden(
        "toast",
        name,
        &GoldenSpec::new(size),
        &init,
        &move |s, window, cx| {
            let events: Events = Rc::default();
            let view = cx.new(|cx| Host::new(s, events, window, cx));
            tweak(window, cx);
            view.update(cx, |h, cx| {
                for t in toasts() {
                    h.push(t, cx);
                }
            });
            cx.new(|cx| widgets::Root::new(view, window, cx))
        },
    );
}

fn no_tweak(_: &mut Window, _: &mut gpui::App) {}

const SMALL: (f32, f32) = (400.0, 92.0);

#[test]
fn golden_info() {
    golden_of(
        "info",
        (400.0, 116.0),
        || {
            vec![Toast::new(
                ToastKind::Info,
                "Your settings were saved by a newer version of cadApp. Changes you make now won't be saved.",
            )]
        },
        no_tweak,
    );
}

#[test]
fn golden_success() {
    golden_of(
        "success",
        SMALL,
        || vec![Toast::new(ToastKind::Success, "Exported bracket.3mf")],
        no_tweak,
    );
}

#[test]
fn golden_warning() {
    golden_of(
        "warning",
        SMALL,
        || {
            vec![Toast::new(
                ToastKind::Warning,
                "Your settings file was damaged, so cadApp started with default settings.",
            )]
        },
        no_tweak,
    );
}

#[test]
fn golden_error() {
    golden_of(
        "error",
        SMALL,
        || {
            vec![Toast::new(
                ToastKind::Error,
                "Couldn't build Extrude 1. The sketch isn't closed.",
            )]
        },
        no_tweak,
    );
}

#[test]
fn golden_with_action() {
    golden_of(
        "action",
        (400.0, 120.0),
        || vec![Toast::new(ToastKind::Success, "Deleted Sketch 2.").with_action("Undo")],
        no_tweak,
    );
}

#[test]
fn golden_long_message_wraps_and_the_close_button_stays_put() {
    golden_of(
        "long",
        (400.0, 150.0),
        || {
            vec![
                Toast::new(
                    ToastKind::Error,
                    "cadApp couldn't save your settings. Changes will last until you quit, and \
                 then they will be lost, so write down anything you want to keep.",
                )
                .with_action("Show details"),
            ]
        },
        no_tweak,
    );
}

#[test]
fn golden_stacked() {
    golden_of(
        "stacked",
        (400.0, 270.0),
        || {
            vec![
                Toast::new(
                    ToastKind::Error,
                    "Couldn't build Extrude 1. The sketch isn't closed.",
                ),
                Toast::new(ToastKind::Warning, "Fillet 1 is almost too thin to print.")
                    .with_action("Show details"),
                Toast::new(ToastKind::Info, "Autosave is on."),
                // Waiting behind the three above: not drawn.
                Toast::new(ToastKind::Success, "You should not see this."),
            ]
        },
        no_tweak,
    );
}

#[test]
fn golden_close_button_hover_and_focus() {
    golden_of(
        "close-hover",
        SMALL,
        || vec![Toast::new(ToastKind::Info, "Autosave is on.")],
        |_, cx| force(cx, "toast-close-0", VisualState::Hover),
    );
    golden_of(
        "close-focus",
        SMALL,
        || vec![Toast::new(ToastKind::Info, "Autosave is on.").with_action("Undo")],
        |_, cx| {
            force(cx, "toast-close-0", VisualState::Focus);
            force(cx, "toast-action-0", VisualState::Hover);
        },
    );
}

#[test]
fn golden_button_focus_and_pressed() {
    let with_action = || vec![Toast::new(ToastKind::Info, "Autosave is on.").with_action("Undo")];
    golden_of("action-focus", (400.0, 120.0), with_action, |_, cx| {
        force(cx, "toast-action-0", VisualState::Focus);
        force(cx, "toast-close-0", VisualState::Pressed);
    });
    golden_of("action-pressed", (400.0, 120.0), with_action, |_, cx| {
        force(cx, "toast-action-0", VisualState::Pressed);
    });
}

// ---------------------------------------------------------------------------------------------
// Behaviour

struct Open<'a> {
    host: Entity<Host>,
    vcx: &'a mut VisualTestContext,
    events: Events,
}

fn open(cx: &mut TestAppContext) -> Open<'_> {
    cx.update(|cx| {
        widgets::init(cx);
        cx.set_reduce_motion(true);
    });
    let events: Events = Rc::default();
    let log = Rc::clone(&events);
    let (root, vcx) = cx.add_window_view(move |window, cx| {
        let view = cx.new(|cx| Host::new(Scheme::Light, log, window, cx));
        widgets::Root::new(view, window, cx)
    });
    vcx.simulate_resize(size(px(400.0), px(300.0)));
    let host = root.read_with(&*vcx, |root, _| root.view().clone());
    let host = host.downcast::<Host>().expect("host");
    Open { host, vcx, events }
}

fn push(o: &mut Open, toast: Toast) -> ToastId {
    let id = o.host.update(o.vcx, |h, cx| h.push(toast, cx));
    o.vcx.run_until_parked();
    id
}

fn advance(o: &mut Open, d: Duration) {
    o.vcx.executor().advance_clock(d);
    o.vcx.run_until_parked();
}

fn shown(o: &mut Open) -> usize {
    o.host
        .read_with(&*o.vcx, |h, cx| h.stack.read(cx).items().len())
}

fn queued(o: &mut Open) -> usize {
    o.host.read_with(&*o.vcx, |h, _| h.queue.len())
}

fn stack(o: &mut Open) -> Entity<ToastStack> {
    o.host.read_with(&*o.vcx, |h, _| h.stack.clone())
}

/// A key press with its release (the keyboard click fires on release).
fn press(vcx: &mut VisualTestContext, k: &'static str) {
    let ks = gpui::Keystroke::parse(k).expect("keystroke");
    vcx.simulate_event(gpui::KeyDownEvent {
        keystroke: ks.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    vcx.simulate_event(gpui::KeyUpEvent { keystroke: ks });
    vcx.run_until_parked();
}

const TICK: Duration = Duration::from_millis(50);

#[gpui::test]
fn a_toast_dismisses_itself_after_five_seconds(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let id = push(&mut o, Toast::new(ToastKind::Info, "Autosave is on."));
    assert_eq!(shown(&mut o), 1);
    advance(&mut o, AUTO_DISMISS.saturating_sub(TICK));
    assert_eq!(shown(&mut o), 1, "still there just before the time is up");
    assert!(o.events.borrow().is_empty());
    advance(&mut o, TICK * 2);
    assert_eq!(*o.events.borrow(), [ToastEvent::Dismiss(id)], "exactly one");
    assert_eq!(shown(&mut o), 0);
    assert_eq!(queued(&mut o), 0);
    // Nothing fires again.
    advance(&mut o, AUTO_DISMISS * 4);
    assert_eq!(o.events.borrow().len(), 1);
}

#[gpui::test]
fn every_non_error_kind_times_out_and_an_error_never_does(cx: &mut TestAppContext) {
    let mut o = open(cx);
    for kind in [ToastKind::Info, ToastKind::Success, ToastKind::Warning] {
        push(&mut o, Toast::new(kind, "x"));
    }
    let error = push(&mut o, Toast::new(ToastKind::Error, "Couldn't build."));
    advance(&mut o, AUTO_DISMISS + TICK);
    // The three on screen went; the error stepped up and has no timer.
    assert_eq!(shown(&mut o), 1);
    assert_eq!(queued(&mut o), 1);
    let s = stack(&mut o);
    assert!(!s.read_with(&*o.vcx, |s, _| s.has_timer(error)));
    advance(&mut o, Duration::from_secs(3600));
    assert_eq!(shown(&mut o), 1, "an error stays until it is closed");
    assert_eq!(o.events.borrow().len(), 3);
}

#[gpui::test]
fn hovering_pauses_the_timer_and_leaving_restarts_it(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let id = push(&mut o, Toast::new(ToastKind::Success, "Exported."));
    advance(&mut o, Duration::from_secs(3));
    let s = stack(&mut o);
    s.update(o.vcx, |s, cx| s.set_hovered(id, true, cx));
    assert!(!s.read_with(&*o.vcx, |s, _| s.has_timer(id)), "paused");
    advance(&mut o, Duration::from_secs(60));
    assert_eq!(shown(&mut o), 1, "still there while hovered");
    s.update(o.vcx, |s, cx| s.set_hovered(id, false, cx));
    advance(&mut o, AUTO_DISMISS.saturating_sub(TICK));
    assert_eq!(shown(&mut o), 1, "the full time starts again");
    advance(&mut o, TICK * 2);
    assert_eq!(shown(&mut o), 0);
    // Hovering a toast that is gone is harmless.
    s.update(o.vcx, |s, cx| s.set_hovered(id, true, cx));
}

#[gpui::test]
fn a_real_pointer_over_the_toast_pauses_it(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let id = push(&mut o, Toast::new(ToastKind::Info, "Autosave is on."));
    let at = o
        .vcx
        .debug_bounds("toast-close-0")
        .expect("close button")
        .center();
    o.vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    let s = stack(&mut o);
    assert!(s.read_with(&*o.vcx, |s, _| s.is_hovered(id)));
    advance(&mut o, AUTO_DISMISS * 3);
    assert_eq!(shown(&mut o), 1);
    o.vcx
        .simulate_mouse_move(gpui::point(px(2.0), px(2.0)), None, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert!(!s.read_with(&*o.vcx, |s, _| s.is_hovered(id)));
    advance(&mut o, AUTO_DISMISS + TICK);
    assert_eq!(shown(&mut o), 0);
}

#[gpui::test]
fn a_waiting_toast_starts_its_time_when_it_comes_on_screen(cx: &mut TestAppContext) {
    let mut o = open(cx);
    for i in 0..=MAX_VISIBLE {
        push(&mut o, Toast::new(ToastKind::Info, format!("toast {i}")));
    }
    assert_eq!(shown(&mut o), MAX_VISIBLE);
    assert_eq!(queued(&mut o), MAX_VISIBLE + 1);
    advance(&mut o, Duration::from_secs(4));
    // The three finish at 5 s; the fourth begins its own five seconds then.
    advance(&mut o, Duration::from_secs(1) + TICK);
    assert_eq!(shown(&mut o), 1);
    advance(&mut o, Duration::from_secs(4));
    assert_eq!(shown(&mut o), 1, "its time began when it appeared");
    advance(&mut o, Duration::from_secs(1) + TICK);
    assert_eq!(shown(&mut o), 0);
}

#[gpui::test]
fn the_close_button_dismisses_and_stops_the_timer(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let error = push(&mut o, Toast::new(ToastKind::Error, "Couldn't build."));
    let at = o.vcx.debug_bounds("toast-close-0").expect("close").center();
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(*o.events.borrow(), [ToastEvent::Dismiss(error)]);
    assert_eq!(shown(&mut o), 0);
}

#[gpui::test]
fn the_action_button_reports_the_action(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let id = push(
        &mut o,
        Toast::new(ToastKind::Success, "Deleted Sketch 2.").with_action("Undo"),
    );
    let at = o
        .vcx
        .debug_bounds("toast-action-0")
        .expect("action")
        .center();
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(*o.events.borrow(), [ToastEvent::Action(id)]);
    assert_eq!(shown(&mut o), 1, "the owner decides whether it goes");
}

#[gpui::test]
fn a_toast_never_takes_keyboard_focus(cx: &mut TestAppContext) {
    let mut o = open(cx);
    a11y::activate(o.vcx);
    push(
        &mut o,
        Toast::new(ToastKind::Error, "Couldn't build.").with_action("Show details"),
    );
    a11y::activate(o.vcx);
    assert!(a11y::tree(o.vcx).focus().is_none(), "nothing focused");
    for sel in ["toast-action-0", "toast-close-0"] {
        let at = o.vcx.debug_bounds(sel).expect(sel).center();
        o.vcx
            .simulate_mouse_down(at, gpui::MouseButton::Left, gpui::Modifiers::none());
        o.vcx
            .simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::none());
        o.vcx.run_until_parked();
    }
    // Close dismissed it, but the point stands: focus was never taken by a press.
    assert!(a11y::tree(o.vcx).focus().is_none());
}

#[gpui::test]
fn the_buttons_are_tab_stops_while_the_toast_is_visible(cx: &mut TestAppContext) {
    let mut o = open(cx);
    a11y::activate(o.vcx);
    push(
        &mut o,
        Toast::new(ToastKind::Error, "Couldn't build.").with_action("Show details"),
    );
    a11y::activate(o.vcx);
    let order = a11y::tab_order(o.vcx, 6);
    assert_eq!(
        order,
        ["Button:Show details", "Button:Dismiss"],
        "{order:?}"
    );
}

#[gpui::test]
fn the_message_is_a_live_region_and_the_controls_are_named(cx: &mut TestAppContext) {
    let mut o = open(cx);
    a11y::activate(o.vcx);
    let tree = a11y::tree(o.vcx);
    assert!(
        tree.find("Group", toast::STACK_LABEL).is_none(),
        "no empty group"
    );
    push(&mut o, Toast::new(ToastKind::Info, "Autosave is on."));
    push(
        &mut o,
        Toast::new(ToastKind::Error, "Couldn't build the model.").with_action("Show details"),
    );
    a11y::activate(o.vcx);
    let tree = a11y::tree(o.vcx);
    assert!(tree.find("Group", toast::STACK_LABEL).is_some());
    assert!(
        tree.find("Status", "Autosave is on.").is_some(),
        "polite live region present"
    );
    // The tree dump does not show the `live` property, so politeness (`ToastKind::assertive`)
    // is unit-tested on the model and the native announcement is owed to SELFTEST.
    assert!(tree.find("Status", "Couldn't build the model.").is_some());
    assert!(tree.find("Image", "Information").is_some(), "kind in words");
    assert!(tree.find("Image", "Error").is_some());
    assert!(tree.find("Button", "Show details").is_some());
    assert_eq!(
        tree.unlabeled(),
        Vec::<String>::new(),
        "every control is named"
    );
    assert!(tree.find("Button", toast::CLOSE_LABEL).is_some());
}

/// Review S1/S2: a leaving card keeps its place and size, keeps the live region's node (so it is
/// not announced again), and has no roles of its own.
#[gpui::test]
fn a_leaving_toast_keeps_its_slot_and_is_not_announced_again(cx: &mut TestAppContext) {
    let mut o = open(cx);
    a11y::activate(o.vcx);
    // Pushed with motion off (so the entrance is over), then the exit is watched with it on.
    push(&mut o, Toast::new(ToastKind::Info, "First."));
    push(
        &mut o,
        Toast::new(ToastKind::Success, "Second.").with_action("Undo"),
    );
    push(&mut o, Toast::new(ToastKind::Warning, "Third."));
    o.vcx.update(|_, cx| cx.set_reduce_motion(false));
    a11y::activate(o.vcx);
    let slot_before = o.vcx.debug_bounds("toast-close-0").expect("close 0");
    let third_before = o.vcx.debug_bounds("toast-close-2").expect("close 2");
    let node = |o: &mut Open, text: &str| {
        a11y::tree(o.vcx)
            .find("Status", text)
            .map(|(_, n)| n["element_id"].to_string())
    };
    let first_node = node(&mut o, "First.").expect("live region");
    assert_ne!(
        node(&mut o, "Second."),
        Some(first_node.clone()),
        "the identity is per element"
    );
    o.vcx
        .simulate_click(slot_before.center(), gpui::Modifiers::none());
    o.vcx.run_until_parked();
    o.vcx.update(|w, _| w.refresh());
    o.vcx.run_until_parked();
    let s = stack(&mut o);
    assert_eq!(s.read_with(&*o.vcx, |s, _| s.leaving_count()), 1, "fading");
    assert_eq!(
        o.vcx.debug_bounds("toast-close-0"),
        Some(slot_before),
        "same slot, same size"
    );
    assert_eq!(o.vcx.debug_bounds("toast-close-2"), Some(third_before));
    assert_eq!(
        node(&mut o, "First."),
        Some(first_node),
        "the same node, so the screen reader says nothing new"
    );
    let tree = a11y::tree(o.vcx);
    assert_eq!(
        tree.find("Button", toast::CLOSE_LABEL).map(|_| ()),
        Some(()),
        "the other toasts' buttons stay"
    );
    assert!(
        tree.find("Image", "Information").is_none(),
        "no roles on the fading card"
    );
    advance(&mut o, toast::exit_duration() + TICK);
    assert_eq!(s.read_with(&*o.vcx, |s, _| s.leaving_count()), 0);
    assert_eq!(shown(&mut o), 2);
    assert_eq!(o.events.borrow().len(), 1, "dismissed once");
}

/// Review S3: keyboard focus inside a toast pauses its timer like hover, blur restarts the full
/// time, and a keyboard dismissal puts focus back where it was.
#[gpui::test]
fn focus_inside_a_toast_pauses_it_and_a_keyboard_dismissal_restores_focus(cx: &mut TestAppContext) {
    let mut o = open(cx);
    a11y::activate(o.vcx);
    let base = o.host.update(o.vcx, |h, cx| {
        let base = cx.focus_handle();
        h.base = Some(base.clone());
        let for_stack = base.clone();
        h.stack.update(cx, |s, _| s.set_restore_focus(for_stack));
        cx.notify();
        base
    });
    push(
        &mut o,
        Toast::new(ToastKind::Info, "Deleted Sketch 2.").with_action("Undo"),
    );
    a11y::activate(o.vcx);
    o.vcx.update(|w, cx| base.focus(w, cx));
    o.vcx.simulate_keystrokes("tab");
    o.vcx.run_until_parked();
    o.vcx.update(|w, _| w.refresh());
    o.vcx.run_until_parked();
    assert_eq!(a11y::tree(o.vcx).focus().as_deref(), Some("Button:Undo"));
    advance(&mut o, Duration::from_secs(10));
    assert_eq!(shown(&mut o), 1, "focus inside pauses it");
    let id = o
        .host
        .read_with(&*o.vcx, |h, _| h.queue.front().map(|(i, _)| i))
        .expect("id");
    let s = stack(&mut o);
    assert!(s.read_with(&*o.vcx, |s, _| s.is_focused(id)));
    // Tab to the close button: still inside.
    o.vcx.simulate_keystrokes("tab");
    o.vcx.run_until_parked();
    assert_eq!(a11y::tree(o.vcx).focus().as_deref(), Some("Button:Dismiss"));
    advance(&mut o, Duration::from_secs(10));
    assert_eq!(
        shown(&mut o),
        1,
        "moving between its buttons is still inside"
    );
    // Back out: the full time starts again.
    o.vcx.simulate_keystrokes("shift-tab shift-tab");
    o.vcx.run_until_parked();
    assert!(o.vcx.update(|w, _| base.is_focused(w)), "back on the base");
    advance(&mut o, AUTO_DISMISS.saturating_sub(TICK));
    assert_eq!(shown(&mut o), 1, "the full time restarted on blur");
    advance(&mut o, TICK * 2);
    assert_eq!(shown(&mut o), 0);

    // A keyboard dismissal gives focus back to where it was, and a frame is drawn with it (so
    // the ring would show), with Reduce Motion off.
    o.vcx.update(|_, cx| cx.set_reduce_motion(false));
    push(
        &mut o,
        Toast::new(ToastKind::Error, "Couldn't build your part."),
    );
    a11y::activate(o.vcx);
    o.vcx.update(|w, cx| base.focus(w, cx));
    o.vcx.simulate_keystrokes("tab");
    o.vcx.run_until_parked();
    assert_eq!(a11y::tree(o.vcx).focus().as_deref(), Some("Button:Dismiss"));
    o.vcx.update(|w, _| w.refresh());
    o.vcx.run_until_parked();
    let drawn = o
        .host
        .read_with(&*o.vcx, |h, _| h.base_focused_at_draw.clone());
    assert!(!drawn.get(), "the toast has focus in the last frame");
    press(o.vcx, "enter");
    advance(&mut o, toast::exit_duration() + TICK);
    assert_eq!(shown(&mut o), 0);
    assert!(
        o.vcx.update(|w, _| base.is_focused(w)),
        "focus did not fall to nothing"
    );
    assert!(drawn.get(), "a frame was drawn with focus back on the base");
}

/// Review R2: a repeated message is a new live-region node, so it is announced again.
#[gpui::test]
fn a_repeated_error_is_announced_again(cx: &mut TestAppContext) {
    let mut o = open(cx);
    a11y::activate(o.vcx);
    let text = "Couldn't build your part.";
    let id = push(&mut o, Toast::new(ToastKind::Error, text));
    a11y::activate(o.vcx);
    let node = |o: &mut Open| {
        a11y::tree(o.vcx)
            .find("Status", text)
            .map(|(_, n)| n["element_id"].to_string())
    };
    let before = node(&mut o).expect("live region");
    assert_eq!(push(&mut o, Toast::new(ToastKind::Error, text)), id);
    a11y::activate(o.vcx);
    assert_eq!(shown(&mut o), 1, "still one toast");
    assert_ne!(node(&mut o).expect("live region"), before, "a new node");
}

/// Review R3: toasts with an action are never merged.
#[gpui::test]
fn toasts_with_an_action_are_not_merged(cx: &mut TestAppContext) {
    let mut o = open(cx);
    push(
        &mut o,
        Toast::new(ToastKind::Info, "Deleted.").with_action("Undo"),
    );
    push(
        &mut o,
        Toast::new(ToastKind::Info, "Deleted.").with_action("Undo"),
    );
    assert_eq!(shown(&mut o), 2);
}

/// Review UI 2: the same message posted again does not stack; it restarts the one toast.
#[gpui::test]
fn a_repeated_message_restarts_the_one_toast(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let first = push(&mut o, Toast::new(ToastKind::Info, "Autosave is on."));
    advance(&mut o, Duration::from_secs(4));
    let again = push(&mut o, Toast::new(ToastKind::Info, "Autosave is on."));
    assert_eq!(again, first);
    assert_eq!(queued(&mut o), 1);
    advance(&mut o, Duration::from_secs(4));
    assert_eq!(shown(&mut o), 1, "its time restarted");
    advance(&mut o, Duration::from_millis(1100));
    assert_eq!(shown(&mut o), 0);
    assert_eq!(o.events.borrow().len(), 1);
}

/// Review UI 2: a failure that is queued behind chatter steps up before it.
#[gpui::test]
fn a_waiting_error_steps_up_before_older_waiting_toasts(cx: &mut TestAppContext) {
    let mut o = open(cx);
    for i in 0..MAX_VISIBLE {
        push(
            &mut o,
            Toast::new(ToastKind::Info, format!("on screen {i}")),
        );
    }
    push(&mut o, Toast::new(ToastKind::Info, "waiting info"));
    let error = push(
        &mut o,
        Toast::new(ToastKind::Error, "Couldn't build your part."),
    );
    advance(&mut o, AUTO_DISMISS + TICK);
    let messages: Vec<String> = o.host.read_with(&*o.vcx, |h, cx| {
        h.stack
            .read(cx)
            .items()
            .iter()
            .map(|t| t.message.clone())
            .collect()
    });
    assert_eq!(messages, ["Couldn't build your part.", "waiting info"]);
    let _ = error;
}

#[gpui::test]
fn reduce_motion_removes_the_exit_fade(cx: &mut TestAppContext) {
    let mut o = open(cx);
    push(&mut o, Toast::new(ToastKind::Success, "Exported."));
    advance(&mut o, AUTO_DISMISS + TICK);
    let s = stack(&mut o);
    assert_eq!(s.read_with(&*o.vcx, |s, _| s.leaving_count()), 0);
}

#[test]
fn every_kind_has_its_own_glyph_and_colour() {
    let c = theme::colors(false, Material::Opaque);
    let glyphs: Vec<_> = ToastKind::ALL.iter().map(|k| toast::glyph_of(*k)).collect();
    for (i, a) in glyphs.iter().enumerate() {
        for b in &glyphs[i + 1..] {
            assert_ne!(a, b, "colour is never the only difference");
        }
    }
    let tints: Vec<_> = ToastKind::ALL
        .iter()
        .map(|k| toast::tint_of(&c, *k))
        .collect();
    assert_eq!(tints[0], c.status_info);
    assert_eq!(tints[3], c.status_danger);
}
