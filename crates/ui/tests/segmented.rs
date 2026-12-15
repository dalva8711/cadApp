//! Segmented control tests (task 2.22): the state gallery in both themes, radio-group semantics
//! in the accessibility tree, arrow keys that select and emit, clicks, the sliding thumb and its
//! instant path under Reduce Motion, and 28 pt hit targets.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test segmented`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use cad_ui::segmented::{
    Move, Segment, SegmentedControl, segment_look, step, stop_index, thumb_left,
};
use cad_ui::theme::{self, Colors, TypeStyle as _};
use cad_ui::tokens::{self, Material};
use cad_ui::toolbar::{HitRects, ToolButton, ToolbarNav};
use cad_ui::widgets::{self, Glyph};
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window, div, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
};

fn icons(disabled_middle: bool) -> Vec<Segment> {
    vec![
        Segment::icon(Glyph::System, "Match system"),
        Segment::icon(Glyph::Light, "Light").disabled(disabled_middle),
        Segment::icon(Glyph::Dark, "Dark"),
    ]
}

fn labels() -> Vec<Segment> {
    vec![
        Segment::text("Match system"),
        Segment::text("Light"),
        Segment::text("Dark"),
    ]
}

// ---------------------------------------------------------------------------------------------
// Pure helpers

#[test]
fn step_moves_to_the_next_enabled_segment_without_wrapping() {
    let all = [true, true, true, true];
    assert_eq!(step(&all, 1, Move::Next), Some(2));
    assert_eq!(step(&all, 1, Move::Prev), Some(0));
    assert_eq!(step(&all, 0, Move::Prev), None, "no wrap at the start");
    assert_eq!(step(&all, 3, Move::Next), None, "no wrap at the end");
    assert_eq!(step(&all, 2, Move::First), Some(0));
    assert_eq!(step(&all, 1, Move::Last), Some(3));
    assert_eq!(step(&all, 0, Move::First), None, "already there");
    let gap = [true, false, true, false];
    assert_eq!(step(&gap, 0, Move::Next), Some(2), "skips a dimmed segment");
    assert_eq!(step(&gap, 2, Move::Prev), Some(0));
    assert_eq!(
        step(&gap, 2, Move::Next),
        None,
        "a trailing dimmed one is not a target"
    );
    assert_eq!(step(&gap, 2, Move::Last), None);
    // Out-of-range and empty inputs never panic.
    assert_eq!(step(&[], 0, Move::Next), None);
    assert_eq!(step(&all, 99, Move::Prev), Some(3));
    assert_eq!(step(&all, usize::MAX, Move::Next), None);
}

#[test]
fn the_tab_stop_is_the_selected_enabled_segment_else_the_first_enabled() {
    assert_eq!(stop_index(&[true, true, true], 2), Some(2));
    assert_eq!(stop_index(&[true, false, true], 1), Some(0));
    assert_eq!(stop_index(&[false, false], 0), None);
    assert_eq!(stop_index(&[true, true], 7), Some(0), "out of range");
    assert_eq!(stop_index(&[], 0), None);
}

#[test]
fn the_thumb_moves_linearly_between_positions_and_clamps() {
    assert!((thumb_left(0.0, 2, 0.0, 4) - 0.0).abs() < 1e-6);
    assert!((thumb_left(0.0, 2, 1.0, 4) - 0.5).abs() < 1e-6);
    assert!((thumb_left(0.0, 2, 0.5, 4) - 0.25).abs() < 1e-6);
    assert!((thumb_left(3.0, 1, 0.5, 4) - 0.5).abs() < 1e-6);
    assert!(
        (thumb_left(0.5, 2, 0.5, 4) - 0.3125).abs() < 1e-6,
        "fractional start"
    );
    assert!((thumb_left(0.0, 2, 7.0, 4) - 0.5).abs() < 1e-6, "clamped");
    assert!(
        (thumb_left(0.0, 2, f32::NAN, 4) - 0.5).abs() < 1e-6,
        "NaN is the end"
    );
    assert!(thumb_left(0.0, 0, 0.0, 0).abs() < 1e-6, "no segments");
    // Out-of-range inputs stay inside the track.
    for (from, to) in [
        (1e19_f32, 0),
        (-5.0, 3),
        (f32::NAN, 2),
        (f32::INFINITY, 1),
        (0.0, usize::MAX),
    ] {
        for t in [0.0, 0.5, 1.0] {
            let l = thumb_left(from, to, t, 4);
            assert!((0.0..=0.75).contains(&l), "{from} {to} {t}: {l}");
        }
    }
}

#[test]
fn looks_follow_the_state_matrix() {
    for dark in [false, true] {
        let c = theme::colors(dark, Material::Opaque);
        let rest = segment_look(&c, false, VisualState::Rest);
        assert_eq!((rest.fill, rest.foreground), (None, c.text_secondary));
        let hover = segment_look(&c, false, VisualState::Hover);
        assert_eq!(
            (hover.fill, hover.foreground),
            (Some(c.control_hover), c.text_primary)
        );
        let pressed = segment_look(&c, false, VisualState::Pressed);
        assert_eq!(pressed.fill, Some(c.control_pressed));
        assert_ne!(hover.fill, pressed.fill);
        // The selected segment's fill is the thumb, so only pressing adds a wash; its label is
        // `text.primary` (spec: secondary on the dark thumb is only 2.95:1).
        for s in [VisualState::Rest, VisualState::Hover, VisualState::Focus] {
            let l = segment_look(&c, true, s);
            assert_eq!((l.fill, l.foreground), (None, c.text_primary), "{s:?}");
        }
        assert_eq!(
            segment_look(&c, true, VisualState::Pressed).fill,
            Some(c.control_pressed)
        );
        for sel in [false, true] {
            let off = segment_look(&c, sel, VisualState::Disabled);
            assert_eq!((off.fill, off.foreground), (None, c.text_disabled));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The state gallery

const GALLERY: (f32, f32) = (760.0, 420.0);

/// `(id, caption, text segments?, selected, forced control state, forced segment state,
/// middle segment dimmed?)`.
type Cell = (
    &'static str,
    &'static str,
    bool,
    usize,
    Option<VisualState>,
    Option<(usize, VisualState)>,
    bool,
);

const CELLS: &[Cell] = &[
    ("g-rest", "rest", false, 1, None, None, false),
    (
        "g-hover",
        "hover (unselected)",
        false,
        0,
        None,
        Some((1, VisualState::Hover)),
        false,
    ),
    (
        "g-pressed",
        "pressed (unselected)",
        false,
        0,
        None,
        Some((2, VisualState::Pressed)),
        false,
    ),
    (
        "g-pressed-sel",
        "pressed (selected)",
        false,
        0,
        None,
        Some((0, VisualState::Pressed)),
        false,
    ),
    (
        "g-focus",
        "keyboard focus",
        false,
        1,
        Some(VisualState::Focus),
        None,
        false,
    ),
    (
        "g-seg-off",
        "one segment dimmed",
        false,
        0,
        None,
        None,
        true,
    ),
    (
        "g-off",
        "whole control dimmed",
        false,
        1,
        Some(VisualState::Disabled),
        None,
        false,
    ),
    ("g-text", "text, rest", true, 1, None, None, false),
    (
        "g-text-hover",
        "text, hover",
        true,
        0,
        None,
        Some((2, VisualState::Hover)),
        false,
    ),
    (
        "g-text-focus",
        "text, focus",
        true,
        2,
        Some(VisualState::Focus),
        None,
        false,
    ),
    (
        "g-text-off",
        "text, dimmed",
        true,
        1,
        Some(VisualState::Disabled),
        None,
        false,
    ),
];

fn force_gallery(cx: &mut gpui::App) {
    for (id, _, _, _, group, seg, _) in CELLS {
        if let Some(s) = group {
            force(cx, id, *s);
        }
        if let Some((i, s)) = seg {
            force(cx, &format!("{id}-{i}"), *s);
        }
    }
}

struct Gallery {
    colors: Colors,
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let cell = move |(id, caption, text, selected, _, _, seg_off): &Cell| {
            let segments = if *text { labels() } else { icons(*seg_off) };
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(tokens::SPACE_2))
                .child(SegmentedControl::new(
                    *id,
                    "Appearance",
                    segments,
                    *selected,
                    c,
                ))
                .child(
                    div()
                        .type_step(tokens::TYPE_CAPTION)
                        .text_color(c.text_secondary)
                        .child(*caption),
                )
        };
        // Icon controls on the toolbar surface, text controls on a raised card (Settings).
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(tokens::SPACE_6))
                    .p(px(tokens::SPACE_6))
                    .bg(c.surface_toolbar_opaque)
                    .children(CELLS.iter().filter(|c| !c.2).map(cell)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(tokens::SPACE_6))
                    .flex_1()
                    .p(px(tokens::SPACE_6))
                    .bg(c.surface_raised)
                    .children(CELLS.iter().filter(|c| c.2).map(cell)),
            )
    }
}

#[test]
fn golden_state_gallery() {
    let init = |cx: &mut gpui::App, _: Scheme| {
        widgets::init(cx);
        force_gallery(cx);
    };
    golden::assert_golden(
        "segmented",
        "states",
        &GoldenSpec::new(GALLERY),
        &init,
        &|s, _, cx| {
            cx.new(|_| Gallery {
                colors: theme::colors(s == Scheme::Dark, Material::Opaque),
            })
        },
    );
}

/// The forced-state override reaches the control: every state paints differently from rest.
#[test]
fn forcing_a_state_changes_the_pixels() {
    let shot = |group: Option<VisualState>, seg: Option<VisualState>| {
        golden::capture(
            &GoldenSpec::new((200.0, 60.0)),
            Scheme::Light,
            golden::default_assets(),
            &|cx, _| {
                widgets::init(cx);
                if let Some(s) = group {
                    force(cx, "f", s);
                }
                if let Some(s) = seg {
                    force(cx, "f-0", s);
                }
            },
            &|s, _, cx| cx.new(|_| One(theme::colors(s == Scheme::Dark, Material::Opaque), 1)),
        )
        .expect("capture")
        .image
    };
    let rest = shot(None, None);
    for (g, s) in [
        (Some(VisualState::Focus), None),
        (Some(VisualState::Disabled), None),
        (None, Some(VisualState::Hover)),
        (None, Some(VisualState::Pressed)),
        (None, Some(VisualState::Disabled)),
    ] {
        assert!(
            !golden::compare(&rest, &shot(g, s)).passes(0.0),
            "{g:?} {s:?}"
        );
    }
}

struct One(Colors, usize);
impl Render for One {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(self.0.surface_toolbar_opaque)
            .p(px(tokens::SPACE_6))
            .child(SegmentedControl::new(
                "f",
                "Appearance",
                icons(false),
                self.1,
                self.0,
            ))
    }
}

// ---------------------------------------------------------------------------------------------
// Behaviour

/// A host that owns the selection and records every `on_change`.
#[allow(clippy::struct_excessive_bools)]
struct Host {
    selected: usize,
    events: Rc<RefCell<Vec<usize>>>,
    text: bool,
    disabled_middle: bool,
    disabled: bool,
    /// Inside a toolbar's roving focus.
    nav: Option<ToolbarNav>,
    /// No segments at all.
    empty: bool,
    /// Whether the owner stores the new index (a controlled control may decline).
    follow: bool,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let events = Rc::clone(&self.events);
        if let Some(nav) = &self.nav {
            nav.begin(window);
        }
        let segments = if self.empty {
            Vec::new()
        } else if self.text {
            labels()
        } else {
            icons(self.disabled_middle)
        };
        let colors = theme::colors(false, Material::Opaque);
        let mut control =
            SegmentedControl::new("theme", "Appearance", segments, self.selected, colors)
                .disabled(self.disabled)
                .on_change(move |i, _, cx| {
                    events.borrow_mut().push(i);
                    this.update(cx, |h, cx| {
                        if h.follow {
                            h.selected = i;
                        }
                        cx.notify();
                    });
                });
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_6))
            .p(px(tokens::SPACE_6));
        if let Some(nav) = &self.nav {
            control = control.nav(nav);
            row = row
                .child(control)
                .child(ToolButton::new("after", Glyph::Select, "After", colors).nav(nav));
        } else {
            row = row.child(control);
        }
        row
    }
}

fn open(
    cx: &mut TestAppContext,
    selected: usize,
    text: bool,
    configure: impl FnOnce(&mut Host),
) -> (
    Entity<Host>,
    Rc<RefCell<Vec<usize>>>,
    &mut VisualTestContext,
) {
    cx.update(widgets::init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let ev = Rc::clone(&events);
    let mut host = Some(Host {
        selected,
        events: ev,
        text,
        disabled_middle: false,
        disabled: false,
        nav: None,
        empty: false,
        follow: true,
    });
    if let Some(h) = host.as_mut() {
        configure(h);
    }
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let v = cx.new(|_| host.take().expect("host"));
        cad_ui::widgets::Root::new(v, window, cx)
    });
    vcx.simulate_resize(size(px(400.), px(120.)));
    a11y::activate(vcx);
    let view = root
        .read_with(vcx, |r, _| r.view().clone())
        .downcast::<Host>()
        .expect("host");
    (view, events, vcx)
}

fn key(vcx: &mut VisualTestContext, keys: &str) -> String {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
    a11y::tree(vcx).focus().unwrap_or_default()
}

fn selected(host: &Entity<Host>, vcx: &mut VisualTestContext) -> usize {
    host.read_with(vcx, |h, _| h.selected)
}

/// Acceptance: radio-group semantics. The tree has a named group, every segment is a named radio,
/// and exactly the chosen one reports `selected` and `toggled`.
#[gpui::test]
fn the_tree_shows_a_radio_group_with_the_selected_segment(cx: &mut TestAppContext) {
    let (host, _, vcx) = open(cx, 1, false, |_| {});
    let tree = a11y::tree(vcx);
    a11y::assert_no_unlabeled(&tree);
    assert!(tree.find("RadioGroup", "Appearance").is_some());
    for (name, sel) in [("Match system", false), ("Light", true), ("Dark", false)] {
        a11y::assert_a11y(
            &tree,
            "RadioButton",
            name,
            &State {
                selected: Some(sel),
                toggled: Some(if sel { "True" } else { "False" }),
                ..State::default()
            },
        );
    }
    // The state follows the owner's selection.
    host.update(vcx, |h, cx| {
        h.selected = 2;
        cx.notify();
    });
    vcx.run_until_parked();
    let tree = a11y::tree(vcx);
    a11y::assert_a11y(
        &tree,
        "RadioButton",
        "Dark",
        &State {
            selected: Some(true),
            toggled: Some("True"),
            ..State::default()
        },
    );
    a11y::assert_a11y(
        &tree,
        "RadioButton",
        "Light",
        &State {
            selected: Some(false),
            toggled: Some("False"),
            ..State::default()
        },
    );
}

/// Text segments are named by their text.
#[gpui::test]
fn text_segments_are_named_by_their_label(cx: &mut TestAppContext) {
    let (_, _, vcx) = open(cx, 0, true, |_| {});
    let tree = a11y::tree(vcx);
    a11y::assert_no_unlabeled(&tree);
    for name in ["Match system", "Light", "Dark"] {
        assert!(tree.find("RadioButton", name).is_some(), "{name}");
    }
}

/// Acceptance: arrow keys change the selection and emit one event per change; Tab enters on the
/// selected segment and the group is one stop.
#[gpui::test]
fn arrow_keys_select_and_emit(cx: &mut TestAppContext) {
    let (host, events, vcx) = open(cx, 1, false, |_| {});
    assert_eq!(key(vcx, "tab"), "RadioButton:Light");
    assert_eq!(key(vcx, "right"), "RadioButton:Dark");
    assert_eq!(selected(&host, vcx), 2);
    assert_eq!(*events.borrow(), [2]);
    assert_eq!(key(vcx, "right"), "RadioButton:Dark", "no wrap at the end");
    assert_eq!(*events.borrow(), [2], "no event when nothing changed");
    assert_eq!(key(vcx, "left"), "RadioButton:Light");
    assert_eq!(key(vcx, "up"), "RadioButton:Match system");
    assert_eq!(
        key(vcx, "left"),
        "RadioButton:Match system",
        "no wrap at the start"
    );
    assert_eq!(key(vcx, "down"), "RadioButton:Light");
    assert_eq!(key(vcx, "end"), "RadioButton:Dark");
    assert_eq!(key(vcx, "home"), "RadioButton:Match system");
    assert_eq!(*events.borrow(), [2, 1, 0, 1, 2, 0]);
    assert_eq!(selected(&host, vcx), 0);
    // Modified arrows are not the control's.
    assert_eq!(key(vcx, "shift-right"), "RadioButton:Match system");
    assert_eq!(*events.borrow(), [2, 1, 0, 1, 2, 0]);
    // One Tab stop: with nothing else focusable, Tab cycles through the one stop (the selected
    // segment) and never visits the other two segments.
    let order = a11y::tab_order(vcx, 6);
    assert_eq!(order, ["RadioButton:Match system"], "{order:?}");
}

/// The Tab stop is the selected segment even after the selection moved, and a dimmed segment is
/// skipped by the arrows.
#[gpui::test]
fn dimmed_segments_are_skipped_and_the_stop_follows_the_selection(cx: &mut TestAppContext) {
    let (host, events, vcx) = open(cx, 0, false, |h| h.disabled_middle = true);
    assert_eq!(key(vcx, "tab"), "RadioButton:Match system");
    assert_eq!(key(vcx, "right"), "RadioButton:Dark");
    assert_eq!(*events.borrow(), [2]);
    assert_eq!(selected(&host, vcx), 2);
    key(vcx, "tab");
    assert_eq!(key(vcx, "shift-tab"), "RadioButton:Dark");
}

/// A dimmed control has no Tab stop and ignores the keyboard.
#[gpui::test]
fn a_dimmed_control_is_not_focusable(cx: &mut TestAppContext) {
    let (_, events, vcx) = open(cx, 1, false, |h| h.disabled = true);
    assert_eq!(key(vcx, "tab"), "", "a dimmed control takes no focus");
    assert_eq!(key(vcx, "right"), "");
    assert!(events.borrow().is_empty());
}

/// Clicks select (one event), and clicking the selected or a dimmed segment emits nothing.
#[gpui::test]
fn clicks_select_and_emit_once(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (host, events, vcx) = open(cx, 0, false, |h| h.disabled_middle = true);
    let centre = |id: &str| {
        rects
            .all()
            .iter()
            .find(|(k, _)| k == id)
            .expect(id)
            .1
            .center()
    };
    vcx.simulate_click(centre("theme-0"), gpui::Modifiers::none());
    vcx.simulate_click(centre("theme-1"), gpui::Modifiers::none());
    assert!(events.borrow().is_empty(), "{:?}", events.borrow());
    vcx.simulate_click(centre("theme-2"), gpui::Modifiers::none());
    assert_eq!(*events.borrow(), [2]);
    assert_eq!(selected(&host, vcx), 2);
    // Outside a toolbar a click focuses the segment, so the arrows work straight away.
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("RadioButton:Dark"));
    assert_eq!(key(vcx, "left"), "RadioButton:Match system");
}

/// Return and Space on a focused segment are a click: they pick it.
#[gpui::test]
fn return_and_space_pick_the_focused_segment(cx: &mut TestAppContext) {
    let (host, events, vcx) = open(cx, 0, false, |_| {});
    key(vcx, "tab");
    // Arrow to the next segment (the host follows), then set the selection back by hand so the
    // focused segment is not the selected one.
    vcx.simulate_keystrokes("right");
    vcx.run_until_parked();
    assert_eq!(*events.borrow(), [1]);
    host.update(vcx, |h, cx| {
        h.selected = 0;
        cx.notify();
    });
    vcx.run_until_parked();
    let press = |vcx: &mut VisualTestContext, k: &'static str| {
        let ks = gpui::Keystroke::parse(k).expect("keystroke");
        vcx.simulate_event(gpui::KeyDownEvent {
            keystroke: ks.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        vcx.simulate_event(gpui::KeyUpEvent { keystroke: ks });
        vcx.run_until_parked();
    };
    press(vcx, "enter");
    assert_eq!(*events.borrow(), [1, 1]);
    host.update(vcx, |h, cx| {
        h.selected = 0;
        cx.notify();
    });
    vcx.run_until_parked();
    press(vcx, "space");
    assert_eq!(*events.borrow(), [1, 1, 1]);
}

// ---------------------------------------------------------------------------------------------
// Layout

/// 28 pt hit targets, equal-width segments, and a thumb that exactly covers the selected one.
#[gpui::test]
fn segments_are_28_pt_equal_width_and_the_thumb_covers_the_selected_one(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    for text in [false, true] {
        let (_, _, _vcx) = open(cx, 1, text, |_| {});
        let all = rects.all();
        let get = |id: &str| all.iter().find(|(k, _)| k == id).expect(id).1;
        let w: Vec<f32> = (0..3)
            .map(|i| f32::from(get(&format!("theme-{i}")).size.width))
            .collect();
        for (i, b) in (0..3).map(|i| (i, get(&format!("theme-{i}")))) {
            assert!(
                f32::from(b.size.width) >= tokens::SIZE_CONTROL_REGULAR - 0.01
                    && f32::from(b.size.height) >= tokens::SIZE_CONTROL_REGULAR - 0.01,
                "text={text} segment {i}: {:?} is under 28 pt",
                b.size
            );
        }
        assert!(
            (w[0] - w[1]).abs() < 0.01 && (w[1] - w[2]).abs() < 0.01,
            "text={text}: unequal segments {w:?}"
        );
        let (thumb, seg) = (get("theme:thumb"), get("theme-1"));
        assert!(
            (f32::from(thumb.left()) - f32::from(seg.left())).abs() < 0.5
                && (f32::from(thumb.size.width) - f32::from(seg.size.width)).abs() < 0.5
                && (f32::from(thumb.top()) - f32::from(seg.top())).abs() < 0.5
                && (f32::from(thumb.size.height) - f32::from(seg.size.height)).abs() < 0.5,
            "text={text}: thumb {thumb:?} vs segment {seg:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Motion

fn thumb_left_of(rects: &HitRects) -> f32 {
    let all = rects.all();
    f32::from(
        all.iter()
            .find(|(k, _)| k == "theme:thumb")
            .expect("thumb")
            .1
            .left(),
    )
}

fn segment_left(rects: &HitRects, i: usize) -> f32 {
    let all = rects.all();
    f32::from(
        all.iter()
            .find(|(k, _)| *k == format!("theme-{i}"))
            .expect("segment")
            .1
            .left(),
    )
}

fn redraw(vcx: &mut VisualTestContext) {
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
}

/// Acceptance: under Reduce Motion the thumb is on the new segment on the very first frame.
#[gpui::test]
fn under_reduce_motion_the_thumb_jumps_at_once(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    cx.update(|cx| cx.set_reduce_motion(true));
    let (host, _, vcx) = open(cx, 0, false, |_| {});
    assert!((thumb_left_of(&rects) - segment_left(&rects, 0)).abs() < 0.5);
    host.update(vcx, |h, cx| {
        h.selected = 2;
        cx.notify();
    });
    redraw(vcx);
    assert!(
        (thumb_left_of(&rects) - segment_left(&rects, 2)).abs() < 0.5,
        "thumb at {} not at {}",
        thumb_left_of(&rects),
        segment_left(&rects, 2)
    );
}

/// With motion the thumb starts on the old segment, is part-way mid-slide, and settles on the new
/// one in `motion.base`.
#[gpui::test]
fn the_thumb_slides_over_motion_base(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    cx.update(|cx| cx.set_reduce_motion(false));
    let (host, _, vcx) = open(cx, 0, false, |_| {});
    host.update(vcx, |h, cx| {
        h.selected = 2;
        cx.notify();
    });
    redraw(vcx);
    let (from, to) = (segment_left(&rects, 0), segment_left(&rects, 2));
    let start = thumb_left_of(&rects);
    assert!(
        (start - from).abs() < 1.0,
        "starts on the old segment: {start} vs {from}"
    );
    vcx.executor().advance_clock(Duration::from_millis(90));
    redraw(vcx);
    let mid = thumb_left_of(&rects);
    assert!(
        mid > from + 1.0 && mid < to - 1.0,
        "mid-slide {mid} not between {from} and {to}"
    );
    vcx.executor().advance_clock(Duration::from_millis(400));
    redraw(vcx);
    assert!(
        (thumb_left_of(&rects) - to).abs() < 0.5,
        "settles on the new segment"
    );
}

/// The control is controlled: if the owner keeps the old index, moving focus back onto the
/// selected segment is not a change and emits nothing.
#[gpui::test]
fn returning_to_the_selected_segment_emits_nothing(cx: &mut TestAppContext) {
    let (host, events, vcx) = open(cx, 0, false, |h| h.follow = false);
    key(vcx, "tab");
    assert_eq!(key(vcx, "right"), "RadioButton:Light");
    assert_eq!(key(vcx, "left"), "RadioButton:Match system");
    assert_eq!(
        *events.borrow(),
        [1],
        "back on the selected segment is not a change"
    );
    assert_eq!(selected(&host, vcx), 0);
}

fn toolbar_nav(h: &mut Host) {
    h.nav = Some(ToolbarNav::new());
}

/// Review: dimming the control while a non-first segment has focus hands focus to the next
/// toolbar entry instead of stranding it on a dead handle.
#[gpui::test]
fn dimming_the_control_with_a_later_segment_focused_hands_focus_on(cx: &mut TestAppContext) {
    let (host, _, vcx) = open(cx, 0, false, toolbar_nav);
    assert_eq!(key(vcx, "tab"), "RadioButton:Match system");
    assert_eq!(key(vcx, "right"), "RadioButton:Light");
    host.update(vcx, |h, cx| {
        h.disabled = true;
        cx.notify();
    });
    vcx.run_until_parked();
    redraw(vcx);
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("Button:After"));
}

/// Inside a toolbar, an owner that declines the change leaves focus where the arrow put it and
/// the control a single Tab stop (the selected segment).
#[gpui::test]
fn an_owner_that_declines_leaves_focus_and_one_stop_in_a_toolbar(cx: &mut TestAppContext) {
    let (_, events, vcx) = open(cx, 0, false, |h| {
        toolbar_nav(h);
        h.follow = false;
    });
    key(vcx, "tab");
    assert_eq!(key(vcx, "right"), "RadioButton:Light");
    assert_eq!(*events.borrow(), [1]);
    let order = a11y::tab_order(vcx, 6);
    assert_eq!(
        order
            .iter()
            .filter(|f| f.starts_with("RadioButton:"))
            .count()
            + order.iter().filter(|f| f.starts_with("Button:")).count(),
        1,
        "one toolbar stop: {order:?}"
    );
}

/// An empty segment list inside a toolbar renders, takes no stop and leaves the rest working.
#[gpui::test]
fn an_empty_control_in_a_toolbar_is_inert(cx: &mut TestAppContext) {
    let (_, events, vcx) = open(cx, 0, false, |h| {
        toolbar_nav(h);
        h.empty = true;
    });
    assert_eq!(key(vcx, "tab"), "Button:After");
    assert_eq!(key(vcx, "left"), "Button:After");
    assert!(events.borrow().is_empty());
}

/// Review: with an out-of-range previous index (the app passes `usize::MAX` for no match) the
/// thumb does not fly in from far away.
#[gpui::test]
fn an_out_of_range_start_does_not_fly_the_thumb_in(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    cx.update(|cx| cx.set_reduce_motion(false));
    let (host, _, vcx) = open(cx, usize::MAX, false, |_| {});
    host.update(vcx, |h, cx| {
        h.selected = 0;
        cx.notify();
    });
    redraw(vcx);
    let width = 3.0 * (segment_left(&rects, 1) - segment_left(&rects, 0));
    let off = (thumb_left_of(&rects) - segment_left(&rects, 0)).abs();
    assert!(off < width, "thumb {off} pt away from its segment");
    assert!(off < 0.5, "no previous thumb, so no slide: {off}");
    // And going out of range and back stays inside the track.
    host.update(vcx, |h, cx| {
        h.selected = usize::MAX;
        cx.notify();
    });
    redraw(vcx);
    host.update(vcx, |h, cx| {
        h.selected = 2;
        cx.notify();
    });
    redraw(vcx);
    assert!((thumb_left_of(&rects) - segment_left(&rects, 2)).abs() < 0.5);
}

/// Review: changing the selection mid-slide continues from where the thumb is drawn.
#[gpui::test]
fn an_interrupted_slide_does_not_jump(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    cx.update(|cx| cx.set_reduce_motion(false));
    let (host, _, vcx) = open(cx, 0, false, |_| {});
    host.update(vcx, |h, cx| {
        h.selected = 2;
        cx.notify();
    });
    redraw(vcx);
    vcx.executor().advance_clock(Duration::from_millis(90));
    redraw(vcx);
    let mid = thumb_left_of(&rects);
    let (a, b) = (segment_left(&rects, 0), segment_left(&rects, 2));
    assert!(mid > a + 1.0 && mid < b - 1.0, "mid-slide {mid}");
    host.update(vcx, |h, cx| {
        h.selected = 0;
        cx.notify();
    });
    redraw(vcx);
    let after = thumb_left_of(&rects);
    assert!((after - mid).abs() < 3.0, "jumped from {mid} to {after}");
    vcx.executor().advance_clock(Duration::from_millis(400));
    redraw(vcx);
    assert!(
        (thumb_left_of(&rects) - a).abs() < 0.5,
        "settles on segment 0"
    );
}

/// Review: a click while a segment holds keyboard focus moves that focus to the clicked segment.
#[gpui::test]
fn a_click_moves_keyboard_focus_to_the_clicked_segment(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (_, _, vcx) = open(cx, 0, false, toolbar_nav);
    key(vcx, "tab");
    let centre = rects
        .all()
        .iter()
        .find(|(k, _)| k == "theme-2")
        .expect("seg")
        .1
        .center();
    vcx.simulate_click(centre, gpui::Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("RadioButton:Dark"));
}

/// Review: the group is horizontal and every radio knows its place in the set.
#[gpui::test]
fn radios_report_their_position_in_the_set(cx: &mut TestAppContext) {
    let (_, _, vcx) = open(cx, 0, false, |_| {});
    let json = vcx.update(|w, _| w.debug_a11y_tree_json()).expect("tree");
    let tree: serde_json::Value = serde_json::from_str(&json).expect("json");
    let nodes = tree["nodes"].as_object().expect("nodes");
    let radio = |name: &str| {
        nodes
            .values()
            .find(|n| n["aria"]["role"] == "RadioButton" && n["aria"]["label"] == name)
            .expect(name)["aria"]
            .clone()
    };
    for (i, name) in ["Match system", "Light", "Dark"].iter().enumerate() {
        let a = radio(name);
        assert_eq!(a["position_in_set"], i + 1, "{name}");
        assert_eq!(a["size_of_set"], 3, "{name}");
    }
    let group = nodes
        .values()
        .find(|n| n["aria"]["role"] == "RadioGroup")
        .expect("group");
    assert!(
        group["aria"]["orientation"]
            .to_string()
            .contains("Horizontal"),
        "{}",
        group["aria"]
    );
}

// ---------------------------------------------------------------------------------------------
// Contrast (section 2.5 style)

fn rgb(c: gpui::Hsla) -> [f64; 3] {
    let c = c.to_rgb();
    [f64::from(c.r), f64::from(c.g), f64::from(c.b)]
}
fn over(top: gpui::Hsla, under: [f64; 3]) -> [f64; 3] {
    let a = f64::from(top.a);
    let t = rgb(top);
    [0, 1, 2].map(|i| t[i] * a + under[i] * (1.0 - a))
}
fn luminance(c: [f64; 3]) -> f64 {
    let lin = |v: f64| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}
fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The segmented control's pairs on every surface it can sit on: the selected label on the thumb
/// and the resting label on the track need 4.5:1; the thumb against the track is a lift, not a
/// boundary, and is reported (see the spec); a pressed unselected segment must be told from the
/// selected thumb.
#[test]
fn segmented_contrast_pairs() {
    for dark in [false, true] {
        let c = theme::colors(dark, Material::Opaque);
        for (name, surface) in [
            ("toolbar", c.surface_toolbar_opaque),
            ("raised", c.surface_raised),
            ("window", c.surface_window),
            ("inspector", c.surface_inspector),
        ] {
            let track = over(c.control_fill, rgb(surface));
            let thumb = over(c.control_selected, track);
            let label = contrast(rgb(c.text_primary), thumb);
            let rest = contrast(over(c.text_secondary, track), track);
            let lift = contrast(thumb, track);
            let pressed = over(c.control_pressed, track);
            let pressed_vs_thumb = contrast(pressed, thumb);
            println!(
                "dark={dark} {name}: label/thumb {label:.2} rest/track {rest:.2} thumb/track {lift:.2} pressed/thumb {pressed_vs_thumb:.2}"
            );
            assert!(
                label >= 4.5,
                "dark={dark} {name}: selected label {label:.2}"
            );
            assert!(rest >= 4.5, "dark={dark} {name}: resting label {rest:.2}");
            assert!(
                lift >= 1.1,
                "dark={dark} {name}: thumb does not lift off the track ({lift:.2})"
            );
            assert!(
                pressed_vs_thumb >= 1.1,
                "dark={dark} {name}: a pressed segment looks like the thumb ({pressed_vs_thumb:.2})"
            );
        }
    }
}
