//! `NumberField` view tests (task 2.25): the state gallery in both themes, the accessibility
//! node ("40 millimeters", range and step), typing and Return (one commit), blur, Escape, arrow
//! steps, a synthetic scrub drag (value, preview and commit events, modifiers, cancel), the
//! pointer-hiding hook, and the `Input` key context that `AppState::text_input_focused` reads.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test number_field`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::assert_is_empty,
    clippy::cast_precision_loss
)]

mod support;

use std::cell::{Cell as Counter, RefCell};
use std::rc::Rc;
use std::time::Duration;

use cad_ui::model::number::VALUE_EPSILON;
use cad_ui::model::{
    NumberCommit, NumberFieldModel, NumberKind, NumberLimits, StepDirection, StepModifiers,
};
use cad_ui::number_field::{HINT_HOLD, NumberField, NumberFieldEvent, install_pointer_visibility};
use cad_ui::theme::{self, Colors, TypeStyle as _};
use cad_ui::tokens::{self, Material};
use cad_ui::widgets;
use gpui::{
    AppContext as _, Context, Entity, IntoElement, Modifiers, MouseButton, ParentElement as _,
    Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
};

fn limits() -> NumberLimits {
    NumberLimits::new(0.1, 500.0, 1.0).expect("valid limits")
}

fn length(value: f64) -> NumberFieldModel {
    NumberFieldModel::new(NumberKind::Length, value, Some(limits())).expect("finite")
}

fn angle(value: f64) -> NumberFieldModel {
    let l = NumberLimits::new(-89.0, 89.0, 0.5).expect("valid limits");
    NumberFieldModel::new(NumberKind::Angle, value, Some(l)).expect("finite")
}

// ---------------------------------------------------------------------------------------------
// The state gallery

const GALLERY: (f32, f32) = (620.0, 560.0);
/// Field width in the gallery (the inspector's content width).
const FIELD_W: f32 = tokens::INSPECTOR_WIDTH - 2.0 * tokens::SPACE_4;

#[derive(Clone, Copy)]
enum Cell {
    Rest,
    Hover,
    Focus,
    Scrubbing,
    Invalid,
    FocusInvalid,
    Clamped,
    Reverted,
    Angle,
    Disabled,
    ReadOnly,
}

const CELLS: &[(Cell, &str, &str)] = &[
    (Cell::Rest, "g-rest", "rest"),
    (Cell::Hover, "g-hover", "hover"),
    (Cell::Focus, "g-focus", "focused"),
    (Cell::Scrubbing, "g-scrub", "scrubbing"),
    (Cell::Invalid, "g-invalid", "invalid (Return on text)"),
    (Cell::FocusInvalid, "g-focus-invalid", "focused and invalid"),
    (Cell::Clamped, "g-clamped", "clamped (warning hint)"),
    (
        Cell::Reverted,
        "g-reverted",
        "blurred on text (warning hint)",
    ),
    (Cell::Angle, "g-angle", "angle"),
    (Cell::Disabled, "g-disabled", "disabled"),
    (Cell::ReadOnly, "g-readonly", "read-only"),
];

struct Gallery {
    colors: Colors,
    fields: Vec<(Entity<NumberField>, &'static str)>,
}

impl Gallery {
    fn new(scheme: Scheme, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dark = scheme == Scheme::Dark;
        theme::apply_theme(dark, Material::Opaque, window, cx);
        let colors = theme::colors(dark, Material::Opaque);
        let fields = CELLS
            .iter()
            .map(|(cell, id, caption)| {
                let (label, model) = match cell {
                    Cell::Angle => ("Taper", angle(15.0)),
                    Cell::Scrubbing => ("Distance", length(40.0)),
                    Cell::ReadOnly => ("Length", length(125.0)),
                    Cell::Hover => ("Height", length(40.0)),
                    Cell::Focus => ("Depth", length(40.0)),
                    _ => ("Width", length(40.0)),
                };
                let field = cx.new(|cx| NumberField::new(*id, label, model, colors, window, cx));
                field.update(cx, |f, cx| match cell {
                    Cell::Scrubbing => {
                        // Drag 24 pt right: 12 steps, so 52 mm.
                        f.press_label(100.0, window, cx);
                        f.drag_to(124.0, StepModifiers::NONE, window, cx);
                    }
                    Cell::Invalid | Cell::FocusInvalid => {
                        f.enter_text("abc", window, cx);
                        f.commit(window, cx);
                    }
                    Cell::Clamped => {
                        f.enter_text("900", window, cx);
                        f.commit(window, cx);
                    }
                    Cell::Reverted => {
                        // Blur with text that is not a number drops it and says why.
                        f.enter_text("abc", window, cx);
                        f.blur(window, cx);
                    }
                    Cell::Disabled => f.set_disabled(true, window, cx),
                    Cell::ReadOnly => f.set_read_only(true, window, cx),
                    _ => {}
                });
                (field, *caption)
            })
            .collect();
        Self { colors, fields }
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let cell = |(field, caption): &(Entity<NumberField>, &'static str)| {
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_1))
                .w(px(FIELD_W))
                .child(
                    div()
                        .type_step(tokens::TYPE_CAPTION)
                        .text_color(c.text_secondary)
                        .child(*caption),
                )
                .child(field.clone())
        };
        div()
            .size_full()
            .bg(c.surface_inspector)
            .p(px(tokens::SPACE_6))
            .flex()
            .flex_wrap()
            .content_start()
            .gap_x(px(tokens::SPACE_6))
            .gap_y(px(tokens::SPACE_8))
            .children(self.fields.iter().map(cell))
    }
}

#[test]
fn golden_state_gallery() {
    let init = |cx: &mut gpui::App, _: Scheme| {
        widgets::init(cx);
        // The message fade is a frame-timed animation; goldens take the instant path.
        cx.set_reduce_motion(true);
        for (cell, id, _) in CELLS {
            match cell {
                Cell::Hover => force(cx, id, VisualState::Hover),
                Cell::Focus | Cell::FocusInvalid => force(cx, id, VisualState::Focus),
                _ => {}
            }
        }
    };
    golden::assert_golden(
        "number_field",
        "states",
        &GoldenSpec::new(GALLERY),
        &init,
        &|s, window, cx| {
            let view = cx.new(|cx| Gallery::new(s, window, cx));
            cx.new(|cx| widgets::Root::new(view, window, cx))
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Behaviour

/// Where the field sits in the host: 24 pt of padding, then the 1 pt border and 8 pt padding put
/// the label's left edge at 33 and its centre line at 24 + 14.
const HOST_PAD: f32 = 24.0;
const LABEL_X: f32 = HOST_PAD + 1.0 + tokens::SPACE_2 + 10.0;
const LABEL_Y: f32 = HOST_PAD + tokens::SIZE_CONTROL_REGULAR / 2.0;

struct Host {
    field: Entity<NumberField>,
    other: gpui::FocusHandle,
    /// Escape presses that reached past the field.
    escapes: Rc<Counter<usize>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let escapes = Rc::clone(&self.escapes);
        div()
            .id("host")
            .on_key_down(move |e, _, _| {
                if e.keystroke.key == "escape" {
                    escapes.set(escapes.get() + 1);
                }
            })
            .size_full()
            .p(px(HOST_PAD))
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .child(div().w(px(FIELD_W)).child(self.field.clone()))
            .child(div().id("other").track_focus(&self.other).child("after"))
    }
}

use gpui::InteractiveElement as _;

type Events = Rc<RefCell<Vec<NumberFieldEvent>>>;

struct Fixture<'a> {
    field: Entity<NumberField>,
    events: Events,
    escapes: Rc<Counter<usize>>,
    vcx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, model: NumberFieldModel) -> Fixture<'_> {
    cx.update(widgets::init);
    let events: Events = Rc::default();
    let sink = Rc::clone(&events);
    let escapes: Rc<Counter<usize>> = Rc::default();
    let esc = Rc::clone(&escapes);
    let slot = Rc::new(RefCell::new(None));
    let out = Rc::clone(&slot);
    let (_root, vcx) = cx.add_window_view(move |window, cx| {
        theme::apply_theme(false, Material::Opaque, window, cx);
        let colors = theme::colors(false, Material::Opaque);
        let field = cx.new(|cx| NumberField::new("width", "Width", model, colors, window, cx));
        cx.subscribe(&field, move |_, _, e: &NumberFieldEvent, _| {
            sink.borrow_mut().push(*e);
        })
        .detach();
        *out.borrow_mut() = Some(field.clone());
        let host = cx.new(|cx| Host {
            field,
            other: cx.focus_handle().tab_stop(true),
            escapes: esc,
        });
        widgets::Root::new(host, window, cx)
    });
    vcx.simulate_resize(size(px(400.), px(160.)));
    // Focus events (the input's `Focus`) only fire in an active window, as in the app.
    vcx.update(|w, _| w.activate_window());
    a11y::activate(vcx);
    let field = slot.borrow_mut().take().expect("field");
    Fixture {
        field,
        events,
        escapes,
        vcx,
    }
}

fn value(f: &Fixture<'_>) -> f64 {
    f.field.read_with(&*f.vcx, |f, _| f.value())
}

fn commits(events: &Events) -> Vec<NumberCommit> {
    events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            NumberFieldEvent::Commit(c) => Some(*c),
            NumberFieldEvent::Preview(_) | NumberFieldEvent::PreviewEnd => None,
        })
        .collect()
}

fn previews(events: &Events) -> Vec<f64> {
    events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            NumberFieldEvent::Preview(v) => Some(*v),
            NumberFieldEvent::Commit(_) | NumberFieldEvent::PreviewEnd => None,
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// Tab to the field. Focus listeners (the input's `Focus` event) run when the frame is drawn, as
/// they do between two real key presses, so draw before typing.
fn focus_field(f: &mut Fixture<'_>) {
    f.vcx.simulate_keystrokes("tab");
    f.vcx.run_until_parked();
    f.vcx.update(|w, _| w.refresh());
    f.vcx.run_until_parked();
}

#[gpui::test]
fn typing_a_number_then_return_commits_one_event(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("12.5");
    f.vcx.simulate_keystrokes("enter");
    f.vcx.run_until_parked();
    assert_eq!(commits(&f.events).len(), 1, "one commit: {:?}", f.events);
    let c = commits(&f.events)[0];
    assert!(near(c.value, 12.5) && near(c.previous, 40.0), "{c:?}");
    assert!(near(value(&f), 12.5));
    assert!(
        previews(&f.events).is_empty(),
        "typing sends no preview: {:?}",
        f.events
    );
    // Blur after the commit changes nothing and sends nothing more.
    f.vcx.simulate_keystrokes("tab");
    f.vcx.run_until_parked();
    assert_eq!(
        commits(&f.events).len(),
        1,
        "blur after Return: no extra event"
    );
}

#[gpui::test]
fn text_with_a_unit_commits_and_unchanged_text_does_not(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("12,5 mm");
    f.vcx.simulate_keystrokes("enter");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 12.5), "decimal comma and unit are accepted");
    // Return again on the formatted value: no second event.
    f.vcx.simulate_keystrokes("enter");
    f.vcx.run_until_parked();
    assert_eq!(commits(&f.events).len(), 1);
}

#[gpui::test]
fn blur_commits_valid_text(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("7");
    f.vcx.simulate_keystrokes("tab");
    f.vcx.run_until_parked();
    assert_eq!(commits(&f.events).len(), 1);
    assert!(near(value(&f), 7.0));
}

#[gpui::test]
fn return_on_invalid_text_shows_the_error_and_keeps_the_text(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("abc");
    f.vcx.simulate_keystrokes("enter");
    f.vcx.run_until_parked();
    assert!(commits(&f.events).is_empty());
    let (invalid, text, message) = f.field.read_with(&*f.vcx, |f, _| {
        (
            f.model().is_invalid(),
            f.model().text(),
            f.model().error_message(),
        )
    });
    assert!(invalid);
    assert_eq!(text, "abc", "the text stays for the user to fix");
    assert_eq!(message, "Enter a number between 0.1 and 500 mm");
    // The message is a live region in the tree.
    let tree = a11y::tree(f.vcx);
    assert!(
        tree.find("Status", "Enter a number between 0.1 and 500 mm")
            .is_some(),
        "error message announced"
    );
    // Typing clears it.
    f.vcx.simulate_keystrokes("backspace");
    f.vcx.run_until_parked();
    assert!(!f.field.read_with(&*f.vcx, |f, _| f.model().is_invalid()));
}

#[gpui::test]
fn blur_on_invalid_text_reverts_and_flashes_a_warning_that_fades(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("abc");
    f.vcx.simulate_keystrokes("tab");
    f.vcx.run_until_parked();
    assert!(commits(&f.events).is_empty());
    assert!(near(value(&f), 40.0));
    let text = f.field.read_with(&*f.vcx, |f, _| f.model().text());
    assert_eq!(text, "40", "the field shows the stored value again");
    let tree = a11y::tree(f.vcx);
    assert!(
        tree.find("Status", "Enter a number between 0.1 and 500 mm")
            .is_some(),
        "not silent: the reason is shown"
    );
    f.vcx
        .executor()
        .advance_clock(HINT_HOLD + Duration::from_millis(50));
    f.vcx.run_until_parked();
    f.vcx.update(|w, _| w.refresh());
    f.vcx.run_until_parked();
    let tree = a11y::tree(f.vcx);
    assert!(
        tree.find("Status", "Enter a number between 0.1 and 500 mm")
            .is_none(),
        "the hint goes away"
    );
}

#[gpui::test]
fn out_of_range_text_clamps_with_a_hint(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("900");
    f.vcx.simulate_keystrokes("enter");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 500.0));
    let c = commits(&f.events);
    assert_eq!(c.len(), 1);
    assert!(c[0].clamp.is_some());
    let tree = a11y::tree(f.vcx);
    assert!(tree.find("Status", "Maximum is 500 mm").is_some());
}

#[gpui::test]
fn escape_reverts_the_text_and_otherwise_passes_through(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("77");
    f.vcx.simulate_keystrokes("escape");
    f.vcx.run_until_parked();
    let text = f.field.read_with(&*f.vcx, |f, _| f.model().text());
    assert_eq!(text, "40", "Escape drops the typing");
    assert!(commits(&f.events).is_empty());
    assert_eq!(f.escapes.get(), 0, "a revert consumes the key");
    // Nothing left to revert: Escape goes on to the parent (it still closes a popover).
    f.vcx.simulate_keystrokes("escape");
    f.vcx.run_until_parked();
    assert_eq!(
        f.escapes.get(),
        1,
        "passed through when there is nothing to undo"
    );
    assert!(commits(&f.events).is_empty());
}

#[gpui::test]
fn arrow_keys_step_with_modifier_multipliers(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_keystrokes("up");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 41.0), "up: +1 step, got {}", value(&f));
    f.vcx.simulate_keystrokes("down");
    f.vcx.simulate_keystrokes("down");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 39.0), "down twice: got {}", value(&f));
    f.vcx.simulate_keystrokes("shift-up");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 39.1), "shift: 0.1x, got {}", value(&f));
    f.vcx.simulate_keystrokes("alt-up");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 49.1), "option: 10x, got {}", value(&f));
    f.vcx.simulate_keystrokes("alt-down");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 39.1), "option down, got {}", value(&f));
    assert_eq!(commits(&f.events).len(), 6, "each step is one commit");
}

#[gpui::test]
fn arrow_steps_start_from_the_typed_value(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("10");
    f.vcx.simulate_keystrokes("up");
    f.vcx.run_until_parked();
    assert!(near(value(&f), 11.0), "got {}", value(&f));
}

fn drag(f: &mut Fixture<'_>, from: f32, to: f32, modifiers: Modifiers) {
    f.vcx
        .simulate_mouse_down(point(px(from), px(LABEL_Y)), MouseButton::Left, modifiers);
    f.vcx.run_until_parked();
    f.vcx.update(|w, _| w.refresh());
    f.vcx.run_until_parked();
    let steps = 4;
    for i in 1..=steps {
        let x = from + (to - from) * (i as f32) / (steps as f32);
        f.vcx.simulate_mouse_move(
            point(px(x), px(LABEL_Y)),
            Some(MouseButton::Left),
            modifiers,
        );
    }
    f.vcx.run_until_parked();
}

fn release(f: &mut Fixture<'_>, at: f32, modifiers: Modifiers) {
    f.vcx
        .simulate_mouse_up(point(px(at), px(LABEL_Y)), MouseButton::Left, modifiers);
    f.vcx.run_until_parked();
}

#[gpui::test]
fn a_synthetic_drag_scrubs_by_two_points_per_step_and_commits_once(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    // Live: the value moved, the stored value did not, nothing is committed yet.
    let (stored, shown, scrubbing) = f.field.read_with(&*f.vcx, |f, _| {
        (f.value(), f.model().shown_value(), f.model().is_scrubbing())
    });
    assert!(near(stored, 40.0), "stored value is untouched mid-drag");
    assert!(near(shown, 50.0), "20 pt = 10 steps, got {shown}");
    assert!(scrubbing);
    assert!(commits(&f.events).is_empty(), "no commit before release");
    let p = previews(&f.events);
    assert!(!p.is_empty() && near(*p.last().unwrap(), 50.0), "{p:?}");
    assert!(
        p.windows(2).all(|w| w[1] > w[0]),
        "previews are distinct and rising: {p:?}"
    );
    release(&mut f, LABEL_X + 20.0, Modifiers::default());
    let c = commits(&f.events);
    assert_eq!(c.len(), 1, "one commit on release: {:?}", f.events);
    assert!(near(c[0].value, 50.0) && near(c[0].previous, 40.0));
    assert!(near(value(&f), 50.0));
    assert!(!f.field.read_with(&*f.vcx, |f, _| f.model().is_scrubbing()));
}

#[gpui::test]
fn a_leftward_drag_decreases_and_shift_and_option_scale_it(cx: &mut TestAppContext) {
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    for (modifiers, expected) in [(Modifiers::default(), 30.0), (shift, 39.0), (alt, 0.1)] {
        let mut f = open(cx, length(40.0));
        drag(&mut f, LABEL_X, LABEL_X - 20.0, modifiers);
        release(&mut f, LABEL_X - 20.0, modifiers);
        let c = commits(&f.events);
        assert_eq!(c.len(), 1, "{modifiers:?}: {:?}", f.events);
        assert!(
            near(c[0].value, expected),
            "{modifiers:?}: expected {expected}, got {}",
            c[0].value
        );
    }
}

#[gpui::test]
fn a_drag_back_to_the_start_commits_nothing_and_ends_the_preview(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    f.vcx.simulate_mouse_move(
        point(px(LABEL_X), px(LABEL_Y)),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    release(&mut f, LABEL_X, Modifiers::default());
    assert!(commits(&f.events).is_empty(), "{:?}", f.events);
    assert!(
        matches!(f.events.borrow().last(), Some(NumberFieldEvent::PreviewEnd)),
        "the preview ends explicitly: {:?}",
        f.events
    );
}

#[gpui::test]
fn escape_cancels_a_scrub_without_a_commit(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    f.vcx.simulate_keystrokes("escape");
    f.vcx.run_until_parked();
    release(&mut f, LABEL_X + 20.0, Modifiers::default());
    assert!(commits(&f.events).is_empty(), "{:?}", f.events);
    assert!(near(value(&f), 40.0));
    assert!(
        matches!(f.events.borrow().last(), Some(NumberFieldEvent::PreviewEnd)),
        "the preview ends explicitly: {:?}",
        f.events
    );
    let text = f.field.read_with(&*f.vcx, |f, _| f.model().text());
    assert_eq!(text, "40");
}

/// `settle` (for an owner about to drop the field) commits valid typed text synchronously and
/// returns it without emitting an event; invalid text is dropped; a scrub is cancelled.
#[gpui::test]
fn settle_returns_the_typed_commit_and_emits_nothing(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("12.5");
    let field = f.field.clone();
    let c = f
        .vcx
        .update(|w, cx| field.update(cx, |f, cx| f.settle(w, cx)));
    assert!(c.is_some_and(|c| near(c.value, 12.5)), "{c:?}");
    assert!(f.events.borrow().is_empty(), "no event: {:?}", f.events);

    let mut g = open(cx, length(40.0));
    focus_field(&mut g);
    g.vcx.simulate_input("abc");
    let field = g.field.clone();
    assert!(
        g.vcx
            .update(|w, cx| field.update(cx, |f, cx| f.settle(w, cx)))
            .is_none()
    );
    assert!(near(value(&g), 40.0));

    let mut h = open(cx, length(40.0));
    drag(&mut h, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    let field = h.field.clone();
    assert!(
        h.vcx
            .update(|w, cx| field.update(cx, |f, cx| f.settle(w, cx)))
            .is_none()
    );
    assert!(near(value(&h), 40.0), "the scrub was cancelled");
}

#[gpui::test]
fn a_scrub_clamps_at_the_limit_with_a_hint(cx: &mut TestAppContext) {
    let mut f = open(cx, length(495.0));
    drag(&mut f, LABEL_X, LABEL_X + 100.0, Modifiers::default());
    release(&mut f, LABEL_X + 100.0, Modifiers::default());
    let c = commits(&f.events);
    assert_eq!(c.len(), 1);
    assert!(near(c[0].value, 500.0));
    assert!(c[0].clamp.is_some());
    assert!(
        a11y::tree(f.vcx)
            .find("Status", "Maximum is 500 mm")
            .is_some()
    );
}

#[gpui::test]
fn a_click_on_the_label_focuses_the_value_and_changes_nothing(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    f.vcx.simulate_mouse_down(
        point(px(LABEL_X), px(LABEL_Y)),
        MouseButton::Left,
        Modifiers::default(),
    );
    release(&mut f, LABEL_X, Modifiers::default());
    assert!(commits(&f.events).is_empty());
    assert!(previews(&f.events).is_empty());
    let focus = a11y::tree(f.vcx).focus().unwrap_or_default();
    assert!(
        focus.starts_with("TextInput"),
        "focus is on the value: {focus}"
    );
}

#[gpui::test]
fn the_pointer_is_hidden_while_scrubbing_and_always_restored(cx: &mut TestAppContext) {
    let log: Rc<RefCell<Vec<bool>>> = Rc::default();
    let sink = Rc::clone(&log);
    cx.update(|cx| install_pointer_visibility(cx, move |hidden| sink.borrow_mut().push(hidden)));
    let mut f = open(cx, length(40.0));
    // A click without a drag never hides it.
    f.vcx.simulate_mouse_down(
        point(px(LABEL_X), px(LABEL_Y)),
        MouseButton::Left,
        Modifiers::default(),
    );
    release(&mut f, LABEL_X, Modifiers::default());
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    drag(&mut f, LABEL_X, LABEL_X + 10.0, Modifiers::default());
    assert_eq!(
        *log.borrow(),
        vec![true],
        "hidden once, however far it moves"
    );
    release(&mut f, LABEL_X + 10.0, Modifiers::default());
    assert_eq!(*log.borrow(), vec![true, false]);
    // Cancelled by Escape: restored.
    log.borrow_mut().clear();
    drag(&mut f, LABEL_X, LABEL_X + 10.0, Modifiers::default());
    f.vcx.simulate_keystrokes("escape");
    f.vcx.run_until_parked();
    assert_eq!(*log.borrow(), vec![true, false]);
}

#[gpui::test]
fn dropping_the_field_mid_scrub_restores_the_pointer(cx: &mut TestAppContext) {
    let log: Rc<RefCell<Vec<bool>>> = Rc::default();
    let sink = Rc::clone(&log);
    cx.update(|cx| install_pointer_visibility(cx, move |hidden| sink.borrow_mut().push(hidden)));
    let colors = theme::colors(false, Material::Opaque);
    cx.update(widgets::init);
    let (field, vcx) = cx.add_window_view(move |window, cx| {
        NumberField::new("w", "Width", length(40.0), colors, window, cx)
    });
    vcx.update(|window, cx| {
        field.update(cx, |f, cx| {
            f.press_label(0.0, window, cx);
            f.drag_to(10.0, StepModifiers::NONE, window, cx);
        });
    });
    assert_eq!(*log.borrow(), vec![true]);
    drop(field);
    // Closing the window releases the view, and with it the field.
    vcx.update(|window, _| window.remove_window());
    vcx.run_until_parked();
    assert_eq!(*log.borrow(), vec![true, false]);
}

// ---------------------------------------------------------------------------------------------
// Accessibility and focus

#[gpui::test]
fn the_tree_has_a_spin_button_with_value_range_and_step(cx: &mut TestAppContext) {
    let f = open(cx, length(40.0));
    let tree = a11y::tree(f.vcx);
    a11y::assert_no_unlabeled(&tree);
    a11y::assert_a11y(
        &tree,
        "SpinButton",
        "Width",
        &State {
            value: Some("40 millimeters"),
            ..State::default()
        },
    );
    let (_, node) = tree.find("SpinButton", "Width").expect("spin button");
    let a = &node["aria"];
    assert_eq!(a["numeric_value"].as_f64(), Some(40.0));
    assert_eq!(a["min_numeric_value"].as_f64(), Some(0.1));
    assert_eq!(a["max_numeric_value"].as_f64(), Some(500.0));
    assert_eq!(a["numeric_value_step"].as_f64(), Some(1.0));
    assert!(
        tree.find("TextInput", "Width").is_some(),
        "the inner text field carries the same name"
    );
}

#[gpui::test]
fn the_spoken_value_follows_the_scrub_and_the_unit(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    let tree = a11y::tree(f.vcx);
    a11y::assert_a11y(
        &tree,
        "SpinButton",
        "Width",
        &State {
            value: Some("50 millimeters"),
            ..State::default()
        },
    );
    release(&mut f, LABEL_X + 20.0, Modifiers::default());
}

#[gpui::test]
fn an_angle_field_speaks_degrees(cx: &mut TestAppContext) {
    cx.update(widgets::init);
    let colors = theme::colors(false, Material::Opaque);
    let (_f, vcx) = cx.add_window_view(move |window, cx| {
        let field = cx.new(|cx| NumberField::new("t", "Taper", angle(1.0), colors, window, cx));
        widgets::Root::new(field, window, cx)
    });
    a11y::activate(vcx);
    let tree = a11y::tree(vcx);
    a11y::assert_a11y(
        &tree,
        "SpinButton",
        "Taper",
        &State {
            value: Some("1 degree"),
            ..State::default()
        },
    );
}

#[gpui::test]
fn the_step_api_behind_the_accessibility_actions_commits_one_step(cx: &mut TestAppContext) {
    let f = open(cx, length(40.0));
    f.vcx.update(|window, cx| {
        f.field.update(cx, |field, cx| {
            field.step(StepDirection::Up, StepModifiers::NONE, window, cx);
        });
    });
    assert!(near(value(&f), 41.0));
    assert_eq!(commits(&f.events).len(), 1);
}

#[gpui::test]
fn a_focused_field_is_in_the_input_key_context(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    let in_input = |f: &mut Fixture<'_>| {
        f.vcx
            .update(|w, _| w.context_stack().iter().any(|c| c.contains("Input")))
    };
    assert!(!in_input(&mut f), "nothing focused yet");
    focus_field(&mut f);
    assert!(
        in_input(&mut f),
        "AppState::text_input_focused reads this key context"
    );
    f.vcx.simulate_keystrokes("tab");
    f.vcx.run_until_parked();
    assert!(!in_input(&mut f), "focus moved on");
}

#[gpui::test]
fn a_disabled_or_read_only_field_cannot_be_changed(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    f.vcx
        .update(|w, cx| f.field.update(cx, |f, cx| f.set_read_only(true, w, cx)));
    f.vcx.run_until_parked();
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    release(&mut f, LABEL_X + 20.0, Modifiers::default());
    f.vcx.update(|window, cx| {
        f.field.update(cx, |field, cx| {
            field.step(StepDirection::Up, StepModifiers::NONE, window, cx);
            field.enter_text("5", window, cx);
            field.commit(window, cx);
        });
    });
    assert!(f.events.borrow().is_empty(), "{:?}", f.events);
    assert!(near(value(&f), 40.0));
    f.vcx
        .update(|w, cx| f.field.update(cx, |f, cx| f.set_disabled(true, w, cx)));
    f.vcx.run_until_parked();
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    release(&mut f, LABEL_X + 20.0, Modifiers::default());
    assert!(f.events.borrow().is_empty());
}

#[gpui::test]
fn external_value_changes_show_unless_the_user_is_typing(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    f.vcx.update(|window, cx| {
        f.field
            .update(cx, |field, cx| field.set_value(25.0, window, cx));
    });
    assert_eq!(f.field.read_with(&*f.vcx, |f, _| f.model().text()), "25");
    focus_field(&mut f);
    f.vcx.simulate_input("9");
    f.vcx.update(|window, cx| {
        f.field
            .update(cx, |field, cx| field.set_value(30.0, window, cx));
    });
    assert_eq!(
        f.field.read_with(&*f.vcx, |f, _| f.model().text()),
        "9",
        "typing is not overwritten"
    );
    assert!(
        f.events.borrow().is_empty(),
        "set_value emits nothing: {:?}",
        f.events
    );
    // Non-finite values are ignored.
    f.vcx.update(|window, cx| {
        f.field
            .update(cx, |field, cx| field.set_value(f64::NAN, window, cx));
    });
    assert!((value(&f) - 30.0).abs() < VALUE_EPSILON);
}

// ---------------------------------------------------------------------------------------------
// Review fixes

#[gpui::test]
fn a_drag_after_typing_commits_the_typed_value_first(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("10");
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    let first = f.events.borrow()[0];
    assert!(
        matches!(first, NumberFieldEvent::Commit(c) if near(c.value, 10.0)),
        "the typed value is committed before any scrub event: {:?}",
        f.events
    );
    release(&mut f, LABEL_X + 20.0, Modifiers::default());
    let c = commits(&f.events);
    assert_eq!(c.len(), 2, "{:?}", f.events);
    assert!(near(c[1].previous, 10.0) && near(c[1].value, 20.0), "{c:?}");
}

#[gpui::test]
fn a_small_movement_is_a_click_not_a_scrub(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    drag(&mut f, LABEL_X, LABEL_X + 2.0, Modifiers::default());
    release(&mut f, LABEL_X + 2.0, Modifiers::default());
    assert!(f.events.borrow().is_empty(), "{:?}", f.events);
    assert!(near(value(&f), 40.0));
    // Past the threshold the scrub counts the whole distance from the press (4 pt = 2 steps).
    let mut g = open(cx, length(40.0));
    drag(&mut g, LABEL_X, LABEL_X + 4.0, Modifiers::default());
    release(&mut g, LABEL_X + 4.0, Modifiers::default());
    assert!(near(value(&g), 42.0), "got {}", value(&g));
}

#[gpui::test]
fn losing_window_activation_cancels_a_scrub(cx: &mut TestAppContext) {
    let log: Rc<RefCell<Vec<bool>>> = Rc::default();
    let sink = Rc::clone(&log);
    cx.update(|cx| install_pointer_visibility(cx, move |hidden| sink.borrow_mut().push(hidden)));
    let mut f = open(cx, length(40.0));
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    assert_eq!(*log.borrow(), vec![true]);
    f.vcx.deactivate_window();
    f.vcx.update(|w, _| w.refresh());
    f.vcx.run_until_parked();
    assert_eq!(*log.borrow(), vec![true, false]);
    assert!(commits(&f.events).is_empty(), "{:?}", f.events);
    assert!(near(value(&f), 40.0));
}

#[gpui::test]
fn becoming_inert_mid_edit_or_mid_scrub_reverts(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("77");
    f.vcx
        .update(|w, cx| f.field.update(cx, |f, cx| f.set_read_only(true, w, cx)));
    f.vcx.run_until_parked();
    assert_eq!(f.field.read_with(&*f.vcx, |f, _| f.model().text()), "40");
    assert!(commits(&f.events).is_empty());
    let log: Rc<RefCell<Vec<bool>>> = Rc::default();
    let sink = Rc::clone(&log);
    cx.update(|cx| install_pointer_visibility(cx, move |hidden| sink.borrow_mut().push(hidden)));
    let mut g = open(cx, length(40.0));
    drag(&mut g, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    g.vcx
        .update(|w, cx| g.field.update(cx, |f, cx| f.set_disabled(true, w, cx)));
    g.vcx.run_until_parked();
    assert_eq!(
        *log.borrow(),
        vec![true, false],
        "the pointer is restored at once"
    );
    assert!(commits(&g.events).is_empty(), "{:?}", g.events);
    assert!(!g.field.read_with(&*g.vcx, |f, _| f.model().is_scrubbing()));
    release(&mut g, LABEL_X + 20.0, Modifiers::default());
    assert!(commits(&g.events).is_empty());
}

#[gpui::test]
fn arrows_do_nothing_during_a_drag_shift_option_steps_and_cmd_option_does_nothing(
    cx: &mut TestAppContext,
) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_keystrokes("shift-alt-up");
    f.vcx.run_until_parked();
    assert!(
        near(value(&f), 41.0),
        "shift-option: a 1x step, got {}",
        value(&f)
    );
    f.vcx.simulate_keystrokes("cmd-alt-up");
    f.vcx.simulate_keystrokes("cmd-alt-down");
    f.vcx.run_until_parked();
    assert!(
        near(value(&f), 41.0),
        "cmd-option arrows (add cursor in the engine) do nothing, got {}",
        value(&f)
    );
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    f.vcx.simulate_keystrokes("up");
    f.vcx.run_until_parked();
    let shown = f.field.read_with(&*f.vcx, |f, _| f.model().shown_value());
    assert!(
        near(shown, 51.0),
        "the scrub value is untouched, got {shown}"
    );
    release(&mut f, LABEL_X + 20.0, Modifiers::default());
    assert_eq!(commits(&f.events).len(), 2, "{:?}", f.events);
}

#[gpui::test]
fn a_click_into_the_value_places_the_caret_instead_of_selecting_all(cx: &mut TestAppContext) {
    let f = open(cx, length(40.0));
    // Far right of the value area, past the text.
    let x = HOST_PAD + FIELD_W - 40.0;
    f.vcx.simulate_mouse_down(
        point(px(x), px(LABEL_Y)),
        MouseButton::Left,
        Modifiers::default(),
    );
    f.vcx.simulate_mouse_up(
        point(px(x), px(LABEL_Y)),
        MouseButton::Left,
        Modifiers::default(),
    );
    f.vcx.run_until_parked();
    f.vcx.update(|w, _| w.refresh());
    f.vcx.run_until_parked();
    f.vcx.simulate_input("5");
    let text = f.field.read_with(&*f.vcx, |f, _| f.model().text());
    assert!(
        text.len() == 3 && text.contains('5'),
        "a pointer focus keeps the text and places the caret (Tab selects all); got {text:?}"
    );
}

#[gpui::test]
fn the_message_is_the_spin_buttons_description(cx: &mut TestAppContext) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("abc");
    f.vcx.simulate_keystrokes("enter");
    f.vcx.run_until_parked();
    let tree = a11y::tree(f.vcx);
    let (_, node) = tree.find("SpinButton", "Width").expect("spin button");
    assert_eq!(
        node["aria"]["description"].as_str(),
        Some("Invalid. Enter a number between 0.1 and 500 mm")
    );
}

#[gpui::test]
fn a_scrub_over_invalid_text_keeps_the_reason_and_starts_from_the_stored_value(
    cx: &mut TestAppContext,
) {
    let mut f = open(cx, length(40.0));
    focus_field(&mut f);
    f.vcx.simulate_input("abc");
    drag(&mut f, LABEL_X, LABEL_X + 20.0, Modifiers::default());
    assert!(commits(&f.events).is_empty(), "{:?}", f.events);
    assert!(
        a11y::tree(f.vcx)
            .find("Status", "Enter a number between 0.1 and 500 mm")
            .is_some(),
        "the reason the text was dropped stays visible"
    );
    let shown = f.field.read_with(&*f.vcx, |f, _| f.model().shown_value());
    assert!(near(shown, 50.0), "scrubbed from 40, got {shown}");
}

/// `VoiceOver` hears why a value can't change and isn't offered to change it; an editable field
/// offers both steps.
#[gpui::test]
fn an_inert_field_says_so_and_offers_no_steps(cx: &mut TestAppContext) {
    fn node(f: &mut Fixture<'_>) -> (String, serde_json::Value) {
        let tree = a11y::tree(f.vcx);
        let (_, n) = tree.find("SpinButton", "Width").expect("the field");
        (n.to_string(), n["aria"]["description"].clone())
    }
    let mut f = open(cx, length(40.0));
    let (all, _) = node(&mut f);
    assert!(
        all.contains("Increment") && all.contains("Decrement"),
        "{all}"
    );

    f.vcx
        .update(|w, cx| f.field.update(cx, |f, cx| f.set_read_only(true, w, cx)));
    f.vcx.run_until_parked();
    let (all, why) = node(&mut f);
    assert!(
        !all.contains("Increment") && !all.contains("Decrement"),
        "{all}"
    );
    assert_eq!(why, "Read-only");
    assert!(
        a11y::tree(f.vcx)
            .find("TextInput", "Width, read-only")
            .is_some(),
        "the focused input says it too"
    );

    f.vcx
        .update(|w, cx| f.field.update(cx, |f, cx| f.set_disabled(true, w, cx)));
    f.vcx.run_until_parked();
    let (all, why) = node(&mut f);
    assert!(!all.contains("Increment"), "{all}");
    assert_eq!(why, "Dimmed");
}
