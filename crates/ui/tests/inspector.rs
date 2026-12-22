//! Inspector panel tests (task 2.26): goldens for the fixture, the empty state, the error fixture,
//! a row showing a number field's hint, and the switch states, in both themes; an
//! `InspectorEvent::Commit` for a number, a switch (click and Space) and a choice; fields kept
//! across frames and dropped with their rows; the restoring `Preview` for a row that vanishes
//! mid-scrub; the free space under every row; the Tab order; and accessibility labels.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test inspector`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::cast_precision_loss,
    clippy::assert_is_empty,
    clippy::needless_pass_by_value
)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use cad_ui::inspector::{EMPTY_HELP, EMPTY_TITLE, FACT_GAP, InspectorPanel, ROW_RESERVE};
use cad_ui::model::fixtures::Fixture;
use cad_ui::model::{
    InspectorEvent, InspectorModel, NumberLimits, PropRow, PropValue, RowKey, Section,
    StepModifiers,
};
use cad_ui::number_field::HINT_HOLD;
use cad_ui::switch::Switch;
use cad_ui::theme::{self, Colors, TypeStyle as _};
use cad_ui::tokens::{self, Material};
use cad_ui::toolbar::HitRects;
use cad_ui::widgets;
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, TestAppContext, VisualTestContext, Window, div, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
};

const W: f32 = tokens::INSPECTOR_WIDTH;

type Events = Rc<RefCell<Vec<InspectorEvent>>>;

/// The owner: shows a model, applies commits to it (as `cad-app` does) and logs every event.
struct Host {
    panel: Entity<InspectorPanel>,
    model: InspectorModel,
    colors: Colors,
    _subscription: Subscription,
}

impl Host {
    fn new(
        scheme: Scheme,
        model: InspectorModel,
        events: Events,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dark = scheme == Scheme::Dark;
        theme::apply_theme(dark, Material::Opaque, window, cx);
        let colors = theme::colors(dark, Material::Opaque);
        let panel = cx.new(|_| InspectorPanel::new(colors));
        panel.update(cx, |p, cx| p.set_model(model.clone(), colors, window, cx));
        let log = Rc::clone(&events);
        let subscription = cx.subscribe_in(
            &panel,
            window,
            move |this, panel, event: &InspectorEvent, window, cx| {
                log.borrow_mut().push(event.clone());
                if let InspectorEvent::Commit { key, value } = event {
                    for section in &mut this.model.sections {
                        for row in &mut section.rows {
                            if &row.key == key {
                                row.value = value.clone();
                            }
                        }
                    }
                    let (model, colors) = (this.model.clone(), this.colors);
                    panel.update(cx, |p, cx| p.set_model(model, colors, window, cx));
                }
            },
        );
        Self {
            panel,
            model,
            colors,
            _subscription: subscription,
        }
    }

    fn show(&mut self, model: InspectorModel, window: &mut Window, cx: &mut Context<Self>) {
        self.model = model.clone();
        let colors = self.colors;
        self.panel
            .update(cx, |p, cx| p.set_model(model, colors, window, cx));
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(self.colors.surface_inspector)
            .child(self.panel.clone())
    }
}

fn key(k: &str) -> RowKey {
    RowKey::from(k)
}

fn init(cx: &mut gpui::App, _: Scheme) {
    widgets::init(cx);
    // The hint's fade and the switch slide are frame-timed; goldens take the instant path.
    cx.set_reduce_motion(true);
}

fn golden_of(
    name: &str,
    size: (f32, f32),
    model: fn() -> InspectorModel,
    tweak: fn(&Entity<InspectorPanel>, &mut Window, &mut gpui::App),
) {
    golden::assert_golden(
        "inspector",
        name,
        &GoldenSpec::new(size),
        &init,
        &move |s, window, cx| {
            let events: Events = Rc::default();
            let view = cx.new(|cx| Host::new(s, model(), events, window, cx));
            let panel = view.read(cx).panel.clone();
            tweak(&panel, window, cx);
            cx.new(|cx| widgets::Root::new(view, window, cx))
        },
    );
}

fn no_tweak(_: &Entity<InspectorPanel>, _: &mut Window, _: &mut gpui::App) {}

#[test]
fn golden_fixture() {
    golden_of(
        "fixture",
        (W, 520.0),
        || Fixture::Typical.inspector(),
        no_tweak,
    );
}

#[test]
fn golden_error_fixture() {
    golden_of("error", (W, 260.0), || Fixture::Error.inspector(), no_tweak);
}

#[test]
fn golden_empty() {
    golden_of("empty", (W, 320.0), InspectorModel::empty, no_tweak);
}

/// A number field's transient hint floats into the free space under its row.
#[test]
fn golden_row_with_a_hint() {
    golden_of(
        "hint",
        (W, 520.0),
        || Fixture::Typical.inspector(),
        |panel, window, cx| {
            let field = panel
                .read(cx)
                .number_field(&key("extrude-1.distance"))
                .cloned()
                .expect("distance field");
            field.update(cx, |f, cx| {
                f.enter_text("5000", window, cx);
                f.commit(window, cx);
            });
        },
    );
}

/// A choice with no valid selection, a value that is not a number, and a read-only switch.
#[test]
fn golden_odd_rows() {
    golden_of(
        "odd",
        (W, 360.0),
        || InspectorModel {
            problem: None,
            sections: vec![Section {
                title: "Odd".to_owned(),
                rows: vec![
                    PropRow::new("o.nan", "Broken", PropValue::Length(f64::NAN)),
                    PropRow::new(
                        "o.choice",
                        "Style",
                        PropValue::Choice {
                            options: vec!["A".to_owned(), "B".to_owned()],
                            selected: 7,
                        },
                    ),
                    PropRow::new(
                        "o.empty",
                        "Empty choice",
                        PropValue::Choice {
                            options: vec![],
                            selected: 0,
                        },
                    ),
                    PropRow::new("o.flag", "Locked", PropValue::Bool(true)).read_only(),
                    PropRow::new(
                        "o.long",
                        "A very long label that must be cut",
                        PropValue::Text("A value that is also much too long to fit".to_owned()),
                    ),
                ],
            }],
        },
        no_tweak,
    );
}

// ---------------------------------------------------------------------------------------------
// Switch gallery

struct SwitchGallery {
    colors: Colors,
}

impl Render for SwitchGallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let cell = |id: &'static str, on: bool, caption: &'static str, off: bool| {
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_3))
                .child(Switch::new(id, caption, on, c).disabled(off))
                .child(
                    div()
                        .type_step(tokens::TYPE_BODY)
                        .text_color(c.text_secondary)
                        .child(caption),
                )
        };
        div()
            .size_full()
            .bg(c.surface_inspector)
            .p(px(tokens::SPACE_4))
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .child(cell("sw-off", false, "Off", false))
            .child(cell("sw-on", true, "On", false))
            .child(cell("sw-off-hover", false, "Off, hover", false))
            .child(cell("sw-on-hover", true, "On, hover", false))
            .child(cell("sw-off-press", false, "Off, pressed", false))
            .child(cell("sw-on-press", true, "On, pressed", false))
            .child(cell("sw-off-focus", false, "Off, focused", false))
            .child(cell("sw-on-focus", true, "On, focused", false))
            .child(cell("sw-off-dim", false, "Off, dimmed", true))
            .child(cell("sw-on-dim", true, "On, dimmed", true))
    }
}

#[test]
fn golden_switch_states() {
    let init = |cx: &mut gpui::App, s: Scheme| {
        init(cx, s);
        force(cx, "sw-off-hover", VisualState::Hover);
        force(cx, "sw-on-hover", VisualState::Hover);
        force(cx, "sw-off-press", VisualState::Pressed);
        force(cx, "sw-on-press", VisualState::Pressed);
        force(cx, "sw-off-focus", VisualState::Focus);
        force(cx, "sw-on-focus", VisualState::Focus);
    };
    golden::assert_golden(
        "inspector",
        "switch",
        &GoldenSpec::new((W, 420.0)),
        &init,
        &|s, window, cx| {
            let dark = s == Scheme::Dark;
            let colors = theme::colors(dark, Material::Opaque);
            let view = cx.new(|cx| {
                theme::apply_theme(dark, Material::Opaque, window, cx);
                SwitchGallery { colors }
            });
            cx.new(|cx| widgets::Root::new(view, window, cx))
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Behaviour

struct Open<'a> {
    host: Entity<Host>,
    events: Events,
    vcx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, model: InspectorModel) -> Open<'_> {
    cx.update(widgets::init);
    let events: Events = Rc::default();
    let log = Rc::clone(&events);
    let slot = Rc::new(RefCell::new(None));
    let out = Rc::clone(&slot);
    let (_root, vcx) = cx.add_window_view(move |window, cx| {
        let host = cx.new(|cx| Host::new(Scheme::Light, model, log, window, cx));
        *out.borrow_mut() = Some(host.clone());
        widgets::Root::new(host, window, cx)
    });
    let host = slot.borrow_mut().take().expect("host");
    vcx.simulate_resize(size(px(W), px(560.0)));
    vcx.update(|w, _| w.activate_window());
    a11y::activate(vcx);
    Open { host, events, vcx }
}

fn commits(events: &Events) -> Vec<(String, PropValue)> {
    events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            InspectorEvent::Commit { key, value } => Some((key.as_str().to_owned(), value.clone())),
            InspectorEvent::Preview { .. } | InspectorEvent::PreviewEnd { .. } => None,
        })
        .collect()
}

/// Keys of the `PreviewEnd` events, in order.
fn ends(events: &Events) -> Vec<String> {
    events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            InspectorEvent::PreviewEnd { key } => Some(key.as_str().to_owned()),
            _ => None,
        })
        .collect()
}

fn previews(events: &Events) -> Vec<(String, PropValue)> {
    events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            InspectorEvent::Preview { key, value } => {
                Some((key.as_str().to_owned(), value.clone()))
            }
            InspectorEvent::Commit { .. } | InspectorEvent::PreviewEnd { .. } => None,
        })
        .collect()
}

fn panel(o: &mut Open<'_>) -> Entity<InspectorPanel> {
    o.host.read_with(&*o.vcx, |h, _| h.panel.clone())
}

fn show(o: &mut Open<'_>, model: InspectorModel) {
    o.host
        .update_in(o.vcx, |h, window, cx| h.show(model, window, cx));
    o.vcx.run_until_parked();
}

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

/// Tab until the focus holder is named `want` (at most `max` presses).
fn tab_to(vcx: &mut VisualTestContext, want: &str, max: usize) {
    for _ in 0..max {
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        if a11y::tree(vcx).focus().as_deref() == Some(want) {
            return;
        }
    }
    panic!("never reached {want}; at {:?}", a11y::tree(vcx).focus());
}

/// Acceptance: a typed number then Return is one `InspectorEvent::Commit` with the row key and a
/// `PropValue::Length`; an angle row commits a `PropValue::Angle`.
#[gpui::test]
fn typing_a_number_commits_one_inspector_event(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "TextInput:Distance", 4);
    o.vcx.simulate_input("12.5");
    o.vcx.simulate_keystrokes("enter");
    o.vcx.run_until_parked();
    assert_eq!(
        commits(&o.events),
        [("extrude-1.distance".to_owned(), PropValue::Length(12.5))]
    );
    // The owner applied it and passed the model back: the field shows it.
    let field = panel(&mut o)
        .read_with(&*o.vcx, |p, _| {
            p.number_field(&key("extrude-1.distance")).cloned()
        })
        .expect("field");
    assert!((field.read_with(&*o.vcx, |f, _| f.value()) - 12.5).abs() < 1e-9);

    tab_to(o.vcx, "TextInput:Taper", 4);
    o.vcx.simulate_input("-15");
    o.vcx.simulate_keystrokes("enter");
    o.vcx.run_until_parked();
    assert_eq!(
        commits(&o.events).last(),
        Some(&("extrude-1.taper".to_owned(), PropValue::Angle(-15.0)))
    );
    assert!(previews(&o.events).is_empty(), "typing never previews");
}

/// A scrub previews (nothing committed) and one `Commit` follows on release.
#[gpui::test]
fn a_scrub_previews_then_commits_once(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    let field = panel(&mut o)
        .read_with(&*o.vcx, |p, _| {
            p.number_field(&key("extrude-1.distance")).cloned()
        })
        .expect("field");
    o.vcx.update(|w, cx| {
        field.update(cx, |f, cx| {
            f.press_label(100.0, w, cx);
            f.drag_to(110.0, StepModifiers::NONE, w, cx);
        });
    });
    o.vcx.run_until_parked();
    assert_eq!(
        previews(&o.events),
        [("extrude-1.distance".to_owned(), PropValue::Length(20.5))],
        "5 steps of 0.1 mm up from 20"
    );
    assert!(commits(&o.events).is_empty());
    assert!(panel(&mut o).read_with(&*o.vcx, |p, _| p.is_previewing(&key("extrude-1.distance"))));
    o.vcx
        .update(|w, cx| field.update(cx, |f, cx| f.release_label(w, cx)));
    o.vcx.run_until_parked();
    assert_eq!(
        commits(&o.events),
        [("extrude-1.distance".to_owned(), PropValue::Length(20.5))]
    );
    assert!(!panel(&mut o).read_with(&*o.vcx, |p, _| p.is_previewing(&key("extrude-1.distance"))));
}

/// Starts a scrub on the Distance field and returns the field.
fn start_scrub(o: &mut Open<'_>) -> Entity<cad_ui::number_field::NumberField> {
    let field = panel(o)
        .read_with(&*o.vcx, |p, _| {
            p.number_field(&key("extrude-1.distance")).cloned()
        })
        .expect("field");
    o.vcx.update(|w, cx| {
        field.update(cx, |f, cx| {
            f.press_label(100.0, w, cx);
            f.drag_to(120.0, StepModifiers::NONE, w, cx);
        });
    });
    o.vcx.run_until_parked();
    field
}

/// Acceptance: a row that goes away mid-scrub gets an explicit `PreviewEnd` (no restoring
/// `Preview` to infer from), so a consumer showing the preview clears it; its field is dropped.
#[gpui::test]
fn a_row_that_vanishes_mid_scrub_ends_its_preview(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    let field = start_scrub(&mut o);
    let weak = field.downgrade();
    drop(field);
    assert_eq!(previews(&o.events).len(), 1);
    assert!(ends(&o.events).is_empty());
    // The selection changes: the row is gone.
    show(&mut o, InspectorModel::empty());
    assert_eq!(ends(&o.events), ["extrude-1.distance"]);
    assert_eq!(previews(&o.events).len(), 1, "no further preview");
    assert!(!panel(&mut o).read_with(&*o.vcx, |p, _| p.is_previewing(&key("extrude-1.distance"))));
    assert!(panel(&mut o).read_with(&*o.vcx, |p, _| {
        p.number_field(&key("extrude-1.distance")).is_none()
    }));
    assert!(weak.upgrade().is_none(), "the field entity is dropped");
    assert!(commits(&o.events).is_empty(), "nothing was committed");
}

/// A cancelled scrub, and one that ends where it began, send `PreviewEnd` (and no commit).
#[gpui::test]
fn a_cancelled_scrub_sends_preview_end(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    let field = start_scrub(&mut o);
    o.vcx
        .update(|w, cx| field.update(cx, |f, cx| f.cancel_scrub(w, cx)));
    o.vcx.run_until_parked();
    assert_eq!(ends(&o.events), ["extrude-1.distance"]);
    assert!(commits(&o.events).is_empty());
    // Back to the start before release.
    o.vcx.update(|w, cx| {
        field.update(cx, |f, cx| {
            f.press_label(100.0, w, cx);
            f.drag_to(110.0, StepModifiers::NONE, w, cx);
            f.drag_to(100.0, StepModifiers::NONE, w, cx);
            f.release_label(w, cx);
        });
    });
    o.vcx.run_until_parked();
    assert_eq!(ends(&o.events).len(), 2);
    assert!(commits(&o.events).is_empty());
}

/// A field rebuilt mid-scrub (same key, new limits) ends the preview like a vanished one, and a
/// kind change (a length that became an angle) ends it without any commit or preview of the old
/// kind.
#[gpui::test]
fn a_rebuilt_row_ends_its_preview(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    let field = start_scrub(&mut o);
    drop(field);
    let mut limited = Fixture::Typical.inspector();
    limited.sections[0].rows[1].limits = Some(NumberLimits::new(1.0, 50.0, 1.0).expect("limits"));
    show(&mut o, limited);
    assert_eq!(ends(&o.events), ["extrude-1.distance"]);
    assert!(!panel(&mut o).read_with(&*o.vcx, |p, _| p.is_previewing(&key("extrude-1.distance"))));

    // Kind change while previewing: no commit, only the end.
    let field = start_scrub(&mut o);
    drop(field);
    let before = o.events.borrow().len();
    let mut angle = Fixture::Typical.inspector();
    angle.sections[0].rows[1].value = PropValue::Angle(20.0);
    angle.sections[0].rows[1].limits = None;
    show(&mut o, angle);
    let after: Vec<InspectorEvent> = o.events.borrow()[before..].to_vec();
    assert_eq!(
        after,
        [InspectorEvent::PreviewEnd {
            key: key("extrude-1.distance")
        }],
        "exactly one PreviewEnd, no Preview or Commit of the old kind"
    );
}

/// Acceptance (review B1): text typed but not committed is committed once when its row goes away
/// (GPUI delivers blur after the frame, too late for the dropped field).
#[gpui::test]
fn typed_text_is_committed_when_the_row_goes_away(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "TextInput:Distance", 4);
    o.vcx.simulate_input("12");
    assert!(commits(&o.events).is_empty());
    show(&mut o, InspectorModel::empty());
    assert_eq!(
        commits(&o.events),
        [("extrude-1.distance".to_owned(), PropValue::Length(12.0))],
        "exactly one commit of 12"
    );
}

/// Typed text that is not a number is dropped, not committed, when its row goes away.
#[gpui::test]
fn invalid_typed_text_is_dropped_when_the_row_goes_away(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "TextInput:Distance", 4);
    o.vcx.simulate_input("abc");
    show(&mut o, InspectorModel::empty());
    assert!(commits(&o.events).is_empty());
}

/// A row that changes kind (a length that became an angle) drops typed text: the number would
/// mean something else.
#[gpui::test]
fn typed_text_is_dropped_when_the_row_changes_kind(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "TextInput:Distance", 4);
    o.vcx.simulate_input("12");
    let mut angle = Fixture::Typical.inspector();
    angle.sections[0].rows[1].value = PropValue::Angle(20.0);
    angle.sections[0].rows[1].limits = None;
    show(&mut o, angle);
    assert!(commits(&o.events).is_empty(), "{:?}", o.events);

    // A row that stays but stops being a number (here a static text row) drops it too.
    let mut o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "TextInput:Distance", 4);
    o.vcx.simulate_input("12");
    let mut text = Fixture::Typical.inspector();
    text.sections[0].rows[1].value = PropValue::Text("n/a".to_owned());
    text.sections[0].rows[1].limits = None;
    show(&mut o, text);
    assert!(commits(&o.events).is_empty(), "{:?}", o.events);
}

/// A row rebuilt with new limits commits what was typed, as the old field parsed it (up to its
/// old limits); the owner validates against the new ones.
#[gpui::test]
fn typed_text_is_committed_when_the_row_is_rebuilt(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "TextInput:Distance", 4);
    o.vcx.simulate_input("90");
    let mut limited = Fixture::Typical.inspector();
    limited.sections[0].rows[1].limits = Some(NumberLimits::new(1.0, 50.0, 1.0).expect("limits"));
    show(&mut o, limited);
    assert_eq!(
        commits(&o.events),
        [("extrude-1.distance".to_owned(), PropValue::Length(90.0))],
        "the old field accepted 90 (its limits went to 1000)"
    );
}

/// A row that stays keeps its field entity (and a value change reaches it); a row that
/// disappears loses it; a theme change reaches the fields without replacing them.
#[gpui::test]
fn fields_are_kept_per_row_across_frames(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    let get = |o: &mut Open<'_>, k: &str| {
        panel(o).read_with(&*o.vcx, |p, _| p.number_field(&key(k)).cloned())
    };
    let first = get(&mut o, "extrude-1.distance").expect("field");
    let id = first.entity_id();

    // The same model, again: nothing is rebuilt.
    show(&mut o, Fixture::Typical.inspector());
    assert_eq!(
        get(&mut o, "extrude-1.distance").map(|f| f.entity_id()),
        Some(id)
    );

    // A new value from the document reaches the same field.
    let mut model = Fixture::Typical.inspector();
    model.sections[0].rows[1].value = PropValue::Length(33.0);
    show(&mut o, model.clone());
    let field = get(&mut o, "extrude-1.distance").expect("field");
    assert_eq!(field.entity_id(), id, "same entity");
    assert!((field.read_with(&*o.vcx, |f, _| f.value()) - 33.0).abs() < 1e-9);

    // Dark colors: same entity.
    let dark = theme::colors(true, Material::Opaque);
    o.host.update_in(o.vcx, |h, window, cx| {
        h.colors = dark;
        let m = h.model.clone();
        h.show(m, window, cx);
    });
    o.vcx.run_until_parked();
    assert_eq!(
        get(&mut o, "extrude-1.distance").map(|f| f.entity_id()),
        Some(id)
    );

    // Changed limits make a new field; a removed row drops its field.
    let mut limited = model.clone();
    limited.sections[0].rows[1].limits = Some(NumberLimits::new(1.0, 50.0, 1.0).expect("limits"));
    show(&mut o, limited);
    let replaced = get(&mut o, "extrude-1.distance").expect("field");
    assert_ne!(replaced.entity_id(), id, "new limits: new field");
    let weak = replaced.downgrade();
    drop((first, field, replaced));
    show(&mut o, Fixture::Error.inspector());
    assert!(get(&mut o, "extrude-1.distance").is_none());
    assert!(get(&mut o, "fillet-1.radius").is_some());
    assert!(
        weak.upgrade().is_none(),
        "the dropped row's field is released"
    );
}

/// While the user is typing in a field, a new stored value does not replace the text.
#[gpui::test]
fn a_new_value_waits_while_typing(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "TextInput:Distance", 4);
    o.vcx.simulate_input("77");
    let mut model = Fixture::Typical.inspector();
    model.sections[0].rows[1].value = PropValue::Length(33.0);
    show(&mut o, model);
    let field = panel(&mut o)
        .read_with(&*o.vcx, |p, _| {
            p.number_field(&key("extrude-1.distance")).cloned()
        })
        .expect("field");
    let text = field.read_with(&*o.vcx, |f, _| f.model().text());
    assert_eq!(text, "77", "the draft stays");
    assert!((field.read_with(&*o.vcx, |f, _| f.value()) - 33.0).abs() < 1e-9);
}

fn centre_of(vcx: &mut VisualTestContext, selector: &'static str) -> gpui::Point<gpui::Pixels> {
    vcx.debug_bounds(selector).expect(selector).center()
}

/// A click on the switch is one `Commit` with the opposite state; the owner's model then drives
/// the toggled state in the accessibility tree.
#[gpui::test]
fn clicking_the_switch_commits_and_the_model_drives_the_state(cx: &mut TestAppContext) {
    let o = open(cx, Fixture::Typical.inspector());
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(
        &tree,
        "Switch",
        "Merge with body",
        &State {
            toggled: Some("True"),
            ..State::default()
        },
    );
    let at = centre_of(o.vcx, "inspector-extrude-1.merge");
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(
        commits(&o.events),
        [("extrude-1.merge".to_owned(), PropValue::Bool(false))]
    );
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(
        &tree,
        "Switch",
        "Merge with body",
        &State {
            toggled: Some("False"),
            ..State::default()
        },
    );
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(
        commits(&o.events).last(),
        Some(&("extrude-1.merge".to_owned(), PropValue::Bool(true)))
    );
    assert_eq!(commits(&o.events).len(), 2, "one event per click");
}

/// Space on the focused switch toggles it (and a click leaves it focused, so Space works next).
#[gpui::test]
fn space_toggles_the_focused_switch(cx: &mut TestAppContext) {
    let o = open(cx, Fixture::Typical.inspector());
    tab_to(o.vcx, "Switch:Merge with body", 8);
    press(o.vcx, "space");
    assert_eq!(
        commits(&o.events),
        [("extrude-1.merge".to_owned(), PropValue::Bool(false))]
    );
    press(o.vcx, "space");
    assert_eq!(commits(&o.events).len(), 2);
    assert_eq!(
        commits(&o.events).last().map(|c| c.1.clone()),
        Some(PropValue::Bool(true))
    );
    // A click focuses it too.
    let at = centre_of(o.vcx, "inspector-extrude-1.merge");
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    assert_eq!(
        a11y::tree(o.vcx).focus().as_deref(),
        Some("Switch:Merge with body")
    );
    press(o.vcx, "space");
    assert_eq!(commits(&o.events).len(), 4, "click then Space");
}

/// The switch's target is 28 pt tall: a click just above its 22 pt track counts.
#[gpui::test]
fn a_switch_has_a_full_size_target(cx: &mut TestAppContext) {
    let o = open(cx, Fixture::Typical.inspector());
    let b = o
        .vcx
        .debug_bounds("inspector-extrude-1.merge")
        .expect("the switch");
    assert!(f32::from(b.size.height) >= tokens::SIZE_CONTROL_REGULAR - 0.01);
    let edge = gpui::point(b.center().x, b.top() + px(1.0));
    o.vcx.simulate_click(edge, gpui::Modifiers::none());
    assert_eq!(commits(&o.events).len(), 1);
}

/// A read-only switch can't be focused or toggled.
#[gpui::test]
fn a_read_only_switch_does_nothing(cx: &mut TestAppContext) {
    let model = InspectorModel {
        problem: None,
        sections: vec![Section {
            title: "S".to_owned(),
            rows: vec![PropRow::new("s.flag", "Locked", PropValue::Bool(true)).read_only()],
        }],
    };
    let o = open(cx, model);
    let at = centre_of(o.vcx, "inspector-s.flag");
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.simulate_keystrokes("tab");
    press(o.vcx, "space");
    assert!(commits(&o.events).is_empty());
    a11y::assert_a11y(
        &a11y::tree(o.vcx),
        "Switch",
        "Locked",
        &State {
            toggled: Some("True"),
            ..State::default()
        },
    );
}

/// Picking another option is one `Commit` carrying every option and the new index.
#[gpui::test]
fn picking_a_choice_commits_the_index(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let o = open(cx, Fixture::Typical.inspector());
    let seg = |i: usize| {
        let id = format!("inspector-extrude-1.direction-{i}");
        rects
            .all()
            .iter()
            .find(|(k, _)| *k == id)
            .expect("segment")
            .1
            .center()
    };
    o.vcx.simulate_click(seg(1), gpui::Modifiers::none());
    o.vcx.run_until_parked();
    let options = ["One side", "Symmetric", "Two sides"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(
        commits(&o.events),
        [(
            "extrude-1.direction".to_owned(),
            PropValue::Choice {
                options: options.clone(),
                selected: 1
            }
        )]
    );
    a11y::assert_a11y(
        &a11y::tree(o.vcx),
        "RadioButton",
        "Symmetric",
        &State {
            selected: Some(true),
            ..State::default()
        },
    );
    // Clicking the chosen one again emits nothing; the arrows pick the neighbour.
    o.vcx.simulate_click(seg(1), gpui::Modifiers::none());
    assert_eq!(commits(&o.events).len(), 1);
    o.vcx.simulate_keystrokes("right");
    o.vcx.run_until_parked();
    assert_eq!(
        commits(&o.events).last().map(|c| c.1.clone()),
        Some(PropValue::Choice {
            options,
            selected: 2
        })
    );
}

/// Tab goes through the rows in order: each number field, the choice (one stop), the switch.
/// Static text rows and read-only fields are not skipped past (a read-only field is still
/// focusable so its value can be copied).
#[gpui::test]
fn tab_walks_the_rows_in_order(cx: &mut TestAppContext) {
    let o = open(cx, Fixture::Typical.inspector());
    let order = a11y::tab_order(o.vcx, 24);
    assert_eq!(
        order,
        [
            "TextInput:Distance",
            "RadioButton:One side",
            "TextInput:Taper",
            "Switch:Merge with body",
            "TextInput:Width, read-only",
            "TextInput:Depth, read-only",
            "TextInput:Height, read-only",
        ]
    );
}

/// Acceptance: every row is labelled, sections are labelled groups, and values read in full.
#[gpui::test]
fn every_row_has_an_accessible_name(cx: &mut TestAppContext) {
    let mut o = open(cx, Fixture::Typical.inspector());
    let tree = a11y::tree(o.vcx);
    a11y::assert_no_unlabeled(&tree);
    let none = State::default();
    for (role, name) in [
        ("Group", "Extrude"),
        ("Group", "Body"),
        ("Label", "Name, Extrude 1"),
        ("RadioGroup", "Direction"),
        ("Switch", "Merge with body"),
    ] {
        a11y::assert_a11y(&tree, role, name, &none);
    }
    // The choice: a named radio group of named radio buttons, one selected.
    for (name, selected) in [
        ("One side", true),
        ("Symmetric", false),
        ("Two sides", false),
    ] {
        a11y::assert_a11y(
            &tree,
            "RadioButton",
            name,
            &State {
                selected: Some(selected),
                toggled: Some(if selected { "True" } else { "False" }),
                ..State::default()
            },
        );
    }
    a11y::assert_a11y(
        &tree,
        "SpinButton",
        "Distance",
        &State {
            value: Some("20 millimeters"),
            ..State::default()
        },
    );
    a11y::assert_a11y(
        &tree,
        "SpinButton",
        "Taper",
        &State {
            value: Some("0 degrees"),
            ..State::default()
        },
    );
    a11y::assert_a11y(
        &tree,
        "SpinButton",
        "Height",
        &State {
            value: Some("20 millimeters"),
            ..State::default()
        },
    );
    // A value that is not a number is announced, not hidden, and never panics.
    show(
        &mut o,
        InspectorModel {
            problem: None,
            sections: vec![Section {
                title: "S".to_owned(),
                rows: vec![PropRow::new(
                    "s.bad",
                    "Broken",
                    PropValue::Angle(f64::INFINITY),
                )],
            }],
        },
    );
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(&tree, "Label", "Broken, Unavailable", &none);
}

/// Acceptance: the empty state reads "No selection" and "Select a feature to see its properties."
#[gpui::test]
fn the_empty_state_says_what_to_do(cx: &mut TestAppContext) {
    let mut o = open(cx, InspectorModel::empty());
    assert_eq!(EMPTY_TITLE, "No selection");
    assert_eq!(EMPTY_HELP, "Select a feature to see its properties.");
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(&tree, "Label", EMPTY_TITLE, &State::default());
    a11y::assert_a11y(&tree, "Label", EMPTY_HELP, &State::default());
    o.vcx.simulate_keystrokes("tab");
    o.vcx.run_until_parked();
    assert_eq!(a11y::tree(o.vcx).focus(), None, "nothing to focus");
    // Rows appear when something is selected.
    show(&mut o, Fixture::Typical.inspector());
    assert!(a11y::tree(o.vcx).find("SpinButton", "Distance").is_some());
}

/// Acceptance: a row that can be edited leaves `space.1` plus one caption line free below it,
/// other rows end with `space.1`, and nothing clips the floating hint: its measured bounds lie
/// inside the row's reserve and the panel.
#[gpui::test]
fn rows_leave_room_for_the_hint(cx: &mut TestAppContext) {
    let o = open(cx, Fixture::Typical.inspector());
    assert!((ROW_RESERVE - (tokens::SPACE_1 + tokens::TYPE_CAPTION.line)).abs() < 1e-6);
    let bounds = |o: &mut Open<'_>, sel: &'static str| o.vcx.debug_bounds(sel).expect(sel);
    let mut o = o;
    let distance = bounds(&mut o, "prop-extrude-1.distance");
    let merge = bounds(&mut o, "prop-extrude-1.merge");
    let name = bounds(&mut o, "prop-extrude-1.name");
    let last = bounds(&mut o, "prop-body-1.height");
    assert!(
        (f32::from(distance.size.height) - (tokens::SIZE_CONTROL_REGULAR + ROW_RESERVE)).abs()
            < 0.5,
        "number row: field plus the hint reserve, {distance:?}"
    );
    for (what, row, gap) in [
        ("switch", merge, ROW_RESERVE),
        ("text", name, FACT_GAP),
        ("read-only number", last, FACT_GAP),
    ] {
        assert!(
            (f32::from(row.size.height) - (tokens::SIZE_CONTROL_REGULAR + gap)).abs() < 0.5,
            "{what} row: control plus its gap, {row:?}"
        );
    }
    // The last row keeps the panel's padding below it inside the scrolled content.
    assert!(
        f32::from(last.bottom()) + tokens::SPACE_4 <= 560.0,
        "the last row ends above the window's bottom padding: {last:?}"
    );

    // A hint shows in that space and stays inside it and the panel.
    let field = panel(&mut o)
        .read_with(&*o.vcx, |p, _| {
            p.number_field(&key("extrude-1.distance")).cloned()
        })
        .expect("field");
    o.vcx.update(|w, cx| {
        field.update(cx, |f, cx| {
            f.enter_text("5000", w, cx);
            f.commit(w, cx);
        });
    });
    o.vcx.run_until_parked();
    let tree = a11y::tree(o.vcx);
    assert!(
        tree.find("Status", "Maximum is 1000 mm").is_some(),
        "hint announced"
    );
    let hint = bounds(&mut o, "inspector-extrude-1.distance-hint");
    let (field_bottom, row_bottom) = (
        f32::from(distance.top()) + tokens::SIZE_CONTROL_REGULAR,
        f32::from(distance.bottom()),
    );
    assert!(
        f32::from(hint.top()) >= field_bottom + tokens::SPACE_1 - 0.5,
        "below the field: {hint:?}"
    );
    assert!(
        f32::from(hint.bottom()) <= row_bottom + 0.5,
        "inside the row's reserve: hint {hint:?}, row {distance:?}"
    );
    assert!(
        f32::from(hint.left()) >= f32::from(distance.left()) - 0.5
            && f32::from(hint.right()) <= f32::from(distance.right()) + 0.5
            && f32::from(hint.bottom()) <= 560.0,
        "inside the panel: {hint:?}"
    );
    // And it goes away by itself.
    o.vcx
        .executor()
        .advance_clock(HINT_HOLD + std::time::Duration::from_millis(100));
    o.vcx.run_until_parked();
    assert!(
        a11y::tree(o.vcx)
            .find("Status", "Maximum is 1000 mm")
            .is_none()
    );
}

/// A feature that failed to build says why above its values, for `VoiceOver` too; others don't.
#[gpui::test]
fn a_failed_feature_says_why(cx: &mut TestAppContext) {
    let why = Fixture::Error.inspector().problem.expect("a reason");
    let o = open(cx, Fixture::Error.inspector());
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(
        &tree,
        "Label",
        &format!("Failed to build. {why}"),
        &State::default(),
    );
    assert!(o.vcx.debug_bounds("inspector-problem").is_some());
}

#[gpui::test]
fn a_healthy_feature_shows_no_problem(cx: &mut TestAppContext) {
    let o = open(cx, Fixture::Typical.inspector());
    assert!(o.vcx.debug_bounds("inspector-problem").is_none());
}

/// The reason shows even when the failed feature has no properties.
#[gpui::test]
fn a_failed_feature_without_properties_still_says_why(cx: &mut TestAppContext) {
    let o = open(
        cx,
        InspectorModel {
            problem: Some("The sketch is open.".to_owned()),
            sections: vec![],
        },
    );
    assert!(o.vcx.debug_bounds("inspector-problem").is_some());
    let tree = a11y::tree(o.vcx);
    assert!(
        tree.find("Label", EMPTY_TITLE).is_none(),
        "not the empty state"
    );
}
