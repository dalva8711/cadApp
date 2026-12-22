//! Timeline strip tests (task 2.27): goldens for the typical, empty, error (rolled back) and
//! long-label strips in both themes, the accessibility tree, and the scroll to the cursor.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test timeline`.
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

mod support;

use cad_ui::model::fixtures::{FILLET_ERROR, Fixture};
use cad_ui::model::{ItemIcon, TimelineModel, TimelineStep};
use cad_ui::theme::{self, Colors};
use cad_ui::timeline::Timeline;
use cad_ui::tokens::{self, Material};
use cad_ui::widgets;
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Role, StatefulInteractiveElement as _, Styled as _, TestAppContext, VisualTestContext,
    Window, div, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
};

/// The strip's body in a default window: the region's height less the shell's header.
const SIZE: (f32, f32) = (
    800.0,
    tokens::TIMELINE_HEIGHT - tokens::TIMELINE_HEIGHT_COLLAPSED,
);

struct Fx {
    colors: Colors,
    model: TimelineModel,
}

impl Render for Fx {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("fx-timeline")
            .role(Role::Region)
            .aria_label("Timeline")
            .size_full()
            .bg(self.colors.surface_inspector)
            .child(Timeline::new(self.colors, self.model.clone()))
    }
}

fn fx(scheme: Scheme, model: TimelineModel) -> Fx {
    Fx {
        colors: theme::colors(scheme == Scheme::Dark, Material::Opaque),
        model,
    }
}

fn many(count: usize) -> Vec<TimelineStep> {
    (1..=count)
        .map(|i| {
            TimelineStep::new(
                format!("extrude-{i}"),
                format!("Extrude {i}"),
                ItemIcon::Extrude,
            )
        })
        .collect()
}

fn long_labels() -> TimelineModel {
    let mut model = Fixture::Typical.timeline();
    model.steps[1].label = "Extrude of the mounting flange with a very long name".into();
    // Before every step: the bar comes first and everything is dimmed.
    model.cursor = 0;
    model
}

fn golden_of(name: &str, model: fn() -> TimelineModel) {
    golden::assert_golden(
        "timeline",
        name,
        &GoldenSpec::new(SIZE),
        &|cx, _| widgets::init(cx),
        &move |s, _, cx| cx.new(|_| fx(s, model())),
    );
}

#[test]
fn golden_typical() {
    golden_of("typical", || Fixture::Typical.timeline());
}

#[test]
fn golden_empty() {
    golden_of("empty", || Fixture::Empty.timeline());
}

#[test]
fn golden_error() {
    golden_of("error", || Fixture::Error.timeline());
}

#[test]
fn golden_long_labels() {
    golden_of("long-labels", long_labels);
}

/// More steps than fit, with the cursor at the end: the last step and the bar are in view.
#[test]
fn golden_scrolled_to_the_end() {
    golden_of("scrolled", || TimelineModel::at_end(many(20)));
}

fn window(cx: &mut TestAppContext, model: TimelineModel) -> (Entity<Fx>, &mut VisualTestContext) {
    cx.update(widgets::init);
    let (view, vcx) = cx.add_window_view(|_, _| fx(Scheme::Light, model));
    vcx.simulate_resize(size(px(SIZE.0), px(SIZE.1)));
    vcx.run_until_parked();
    a11y::activate(vcx);
    (view, vcx)
}

#[gpui::test]
fn the_strip_is_a_named_list_whose_steps_say_their_state(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Fixture::Error.timeline());
    let tree = a11y::tree(vcx);
    a11y::assert_a11y(&tree, "List", "Features", &State::default());
    for label in [
        "Sketch 1",
        "Extrude 1, failed to build",
        "Sketch 2, made by Claude",
        "Fillet 1, failed to build",
        "Chamfer 1, suppressed, rolled back",
        "Hole 1, made by Claude, rolled back",
    ] {
        assert!(tree.find("ListItem", label).is_some(), "{label}");
    }
    let (_, node) = tree
        .find("ListItem", "Fillet 1, failed to build")
        .expect("the failed step");
    assert_eq!(
        node["aria"]["description"].as_str(),
        Some(FILLET_ERROR),
        "the reason is the description"
    );
    a11y::assert_no_unlabeled(&tree);
}

#[gpui::test]
fn the_empty_strip_shows_its_message_and_no_list(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, TimelineModel::empty());
    let tree = a11y::tree(vcx);
    assert!(
        tree.find("Label", "Features you add appear here.")
            .is_some()
    );
    assert!(tree.find("List", "Features").is_none());
}

/// A stale cursor past the end, and one step, render without a panic.
#[gpui::test]
fn a_cursor_out_of_range_is_harmless(cx: &mut TestAppContext) {
    let mut model = TimelineModel::at_end(many(1));
    model.cursor = usize::MAX;
    let (_, vcx) = window(cx, model);
    assert!(a11y::tree(vcx).find("ListItem", "Extrude 1").is_some());
}

/// The strip goes to the cursor when the cursor moves, and leaves the user's own scrolling alone
/// on any other redraw.
#[gpui::test]
fn it_follows_the_cursor_but_not_other_redraws(cx: &mut TestAppContext) {
    // The test window opens wide and is then made narrow, so move the cursor once at this width.
    let mut start = TimelineModel::at_end(many(40));
    start.cursor = 0;
    let (view, vcx) = window(cx, start);
    view.update(vcx, |fx, cx| {
        fx.model.cursor = 40;
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    let left = |vcx: &mut VisualTestContext, i: usize| {
        let name: &'static str = Box::leak(format!("timeline-step-{i}").into_boxed_str());
        f32::from(vcx.debug_bounds(name).expect("a step").left())
    };
    let at_end = left(vcx, 39);
    assert!(at_end < SIZE.0, "opens at the cursor, {at_end}");
    vcx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(px(300.0), px(12.0)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(500.0), px(0.0))),
        ..Default::default()
    });
    vcx.run_until_parked();
    let scrolled = left(vcx, 39);
    assert!(scrolled > at_end + 400.0, "{at_end} -> {scrolled}");
    view.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    assert!((left(vcx, 39) - scrolled).abs() < 0.5, "a redraw keeps it");
    view.update(vcx, |fx, cx| {
        fx.model.cursor = 1;
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    // The bar sits just before step 1.
    let next = left(vcx, 1);
    assert!((0.0..SIZE.0).contains(&next), "back at the cursor, {next}");
}
