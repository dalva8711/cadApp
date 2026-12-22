//! Settings page tests (task 2.34): goldens in both themes (rest, Dark chosen, keyboard focus),
//! the page's geometry (it fits the fixed window, rows are `ROW_HEIGHT`, controls are at least
//! 28 pt), one `SettingsEvent` per pick by click and by arrow key, a controlled `set_look` that
//! emits nothing, Tab reaching the control, and the accessibility names.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test settings`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use cad_ui::settings::{
    NATURAL_HEIGHT, ROW_HEIGHT, SELECTOR_CARD, SELECTOR_THEME_HELP, SELECTOR_THEME_ROW,
    SELECTOR_UNITS_ROW, SettingsEvent, SettingsView, THEME_HELP, THEME_ROW_HEIGHT, ThemeChoice,
    WINDOW_HEIGHT, WINDOW_WIDTH,
};
use cad_ui::theme::{self, Colors};
use cad_ui::tokens::{self, Material};
use cad_ui::toolbar::HitRects;
use cad_ui::widgets;
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
};

fn spec() -> GoldenSpec {
    GoldenSpec::new((WINDOW_WIDTH, WINDOW_HEIGHT))
}

fn colors(scheme: Scheme) -> Colors {
    theme::colors(scheme == Scheme::Dark, Material::Opaque)
}

// ---------------------------------------------------------------------------------------------
// Goldens

fn golden_with(name: &str, choice: ThemeChoice, focus: bool) {
    let init = move |cx: &mut gpui::App, _: Scheme| {
        widgets::init(cx);
        if focus {
            force(cx, "settings-theme", VisualState::Focus);
        }
    };
    golden::assert_golden("settings", name, &spec(), &init, &move |s, _, cx| {
        cx.new(|cx| SettingsView::new(colors(s), choice, cx))
    });
}

#[test]
fn golden_page_system() {
    golden_with("page", ThemeChoice::System, false);
}

#[test]
fn golden_page_dark_chosen() {
    golden_with("page-dark-chosen", ThemeChoice::Dark, false);
}

#[test]
fn golden_page_keyboard_focus() {
    golden_with("page-focus", ThemeChoice::Light, true);
}

// ---------------------------------------------------------------------------------------------
// Pure

#[test]
fn choices_round_trip_through_their_index() {
    for (i, t) in ThemeChoice::ALL.iter().enumerate() {
        assert_eq!(t.index(), i);
        assert_eq!(ThemeChoice::from_index(i), Some(*t));
    }
    assert_eq!(ThemeChoice::from_index(3), None);
    assert_eq!(ThemeChoice::from_index(usize::MAX), None);
    let labels: Vec<_> = ThemeChoice::ALL.iter().map(|t| t.label()).collect();
    assert_eq!(labels, ["System", "Light", "Dark"]);
}

#[test]
fn the_window_size_is_on_the_grid() {
    // The content size is a layout metric: a multiple of 4.
    assert!((WINDOW_WIDTH % 4.0).abs() < f32::EPSILON);
    assert!((WINDOW_HEIGHT % 4.0).abs() < f32::EPSILON);
    // The window height is the layout's natural height rounded up to the grid.
    let slack = std::hint::black_box(WINDOW_HEIGHT) - NATURAL_HEIGHT;
    assert!(
        (0.0..4.0).contains(&slack),
        "{WINDOW_HEIGHT} vs natural {NATURAL_HEIGHT}"
    );
    assert!((ROW_HEIGHT % 4.0).abs() < f32::EPSILON);
}

// ---------------------------------------------------------------------------------------------
// Behaviour

type Events = Rc<RefCell<Vec<SettingsEvent>>>;

struct Open<'a> {
    view: Entity<SettingsView>,
    events: Events,
    vcx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, choice: ThemeChoice, scheme: Scheme) -> Open<'_> {
    cx.update(widgets::init);
    let events: Events = Rc::default();
    let (view, vcx) =
        cx.add_window_view(move |_, cx| SettingsView::new(colors(scheme), choice, cx));
    let log = Rc::clone(&events);
    vcx.update(|_, cx| {
        cx.subscribe(&view, move |_, e: &SettingsEvent, _| {
            log.borrow_mut().push(*e);
        })
        .detach();
    });
    let page = view.read_with(vcx, |v, _| v.page_focus());
    vcx.update(|w, cx| page.focus(w, cx));
    vcx.simulate_resize(size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)));
    a11y::activate(vcx);
    Open { view, events, vcx }
}

fn key(o: &mut Open<'_>, keys: &str) -> String {
    o.vcx.simulate_keystrokes(keys);
    o.vcx.run_until_parked();
    a11y::tree(o.vcx).focus().unwrap_or_default()
}

/// Tab reaches the Theme control on its selected segment, and the arrows pick: one event per
/// change, none at either end.
#[gpui::test]
fn arrows_pick_a_theme_and_emit_once_each(cx: &mut TestAppContext) {
    let mut o = open(cx, ThemeChoice::System, Scheme::Light);
    assert_eq!(key(&mut o, "tab"), "RadioButton:System");
    assert_eq!(key(&mut o, "right"), "RadioButton:Light");
    assert_eq!(key(&mut o, "right"), "RadioButton:Dark");
    assert_eq!(key(&mut o, "right"), "RadioButton:Dark", "no wrap");
    assert_eq!(
        *o.events.borrow(),
        [
            SettingsEvent::Theme(ThemeChoice::Light),
            SettingsEvent::Theme(ThemeChoice::Dark)
        ]
    );
    assert_eq!(o.view.read_with(o.vcx, |v, _| v.theme()), ThemeChoice::Dark);
    assert_eq!(key(&mut o, "home"), "RadioButton:System");
    assert_eq!(o.events.borrow().len(), 3);
}

/// A click picks (one event) and the page shows it at once; clicking the chosen segment is
/// silent.
#[gpui::test]
fn a_click_picks_and_shows_it_at_once(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let o = open(cx, ThemeChoice::System, Scheme::Dark);
    let centre = |id: &str| {
        rects
            .all()
            .iter()
            .find(|(k, _)| k == id)
            .expect(id)
            .1
            .center()
    };
    o.vcx
        .simulate_click(centre("settings-theme-0"), gpui::Modifiers::none());
    assert!(o.events.borrow().is_empty(), "the chosen one is silent");
    o.vcx
        .simulate_click(centre("settings-theme-2"), gpui::Modifiers::none());
    assert_eq!(
        *o.events.borrow(),
        [SettingsEvent::Theme(ThemeChoice::Dark)]
    );
    // Without any owner reply, the page already shows Dark as chosen.
    let tree = a11y::tree(o.vcx);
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
}

/// The owner's `set_look` moves the selection and the colours without emitting anything (a
/// theme chosen from the menu bar moves the thumb here too).
#[gpui::test]
fn set_look_follows_the_owner_silently(cx: &mut TestAppContext) {
    let o = open(cx, ThemeChoice::System, Scheme::Light);
    let dark = colors(Scheme::Dark);
    o.view
        .update(o.vcx, |v, cx| v.set_look(ThemeChoice::Dark, dark, cx));
    o.vcx.run_until_parked();
    assert!(o.events.borrow().is_empty());
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(
        &tree,
        "RadioButton",
        "Dark",
        &State {
            selected: Some(true),
            ..State::default()
        },
    );
    a11y::assert_a11y(
        &tree,
        "RadioButton",
        "System",
        &State {
            selected: Some(false),
            ..State::default()
        },
    );
}

#[gpui::test]
fn the_tree_names_the_page_the_control_and_the_units(cx: &mut TestAppContext) {
    let o = open(cx, ThemeChoice::Light, Scheme::Light);
    let tree = a11y::tree(o.vcx);
    a11y::assert_no_unlabeled(&tree);
    assert!(tree.find("Group", "Appearance").is_some(), "page group");
    assert!(
        tree.find("Heading", "Appearance").is_none(),
        "no visible heading"
    );
    assert!(tree.find("RadioGroup", "Theme").is_some(), "theme group");
    for name in ["System", "Light", "Dark"] {
        assert!(tree.find("RadioButton", name).is_some(), "{name}");
    }
    assert!(
        tree.find("Label", "Units, Millimeters").is_some(),
        "the read-only units row"
    );
    assert!(
        tree.find("Label", THEME_HELP).is_some(),
        "the help line is read"
    );
    a11y::assert_a11y(
        &tree,
        "RadioButton",
        "Light",
        &State {
            selected: Some(true),
            ..State::default()
        },
    );
}

/// Tab stops: the theme control is the only one (units is read-only text).
#[gpui::test]
fn the_theme_control_is_the_only_tab_stop(cx: &mut TestAppContext) {
    let o = open(cx, ThemeChoice::Dark, Scheme::Light);
    let order = a11y::tab_order(o.vcx, 6);
    assert_eq!(order, ["RadioButton:Dark"], "{order:?}");
}

/// Geometry: the page fits its fixed window with its own margin, rows are `ROW_HEIGHT` and
/// aligned, and the control is a full 28 pt target.
#[gpui::test]
fn the_page_fits_the_window_and_the_rows_line_up(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let o = open(cx, ThemeChoice::System, Scheme::Light);
    let mut b = |sel: &'static str| o.vcx.debug_bounds(sel).expect(sel);
    let card = b(SELECTOR_CARD);
    let theme = b(SELECTOR_THEME_ROW);
    let units = b(SELECTOR_UNITS_ROW);
    let help = b(SELECTOR_THEME_HELP);
    let f = |p: gpui::Pixels| f32::from(p);
    assert!((f(theme.size.height) - THEME_ROW_HEIGHT).abs() < 0.5);
    assert!((f(units.size.height) - ROW_HEIGHT).abs() < 0.5);
    assert!((f(theme.origin.x) - f(units.origin.x)).abs() < 0.5);
    assert!((f(card.origin.x) - tokens::SPACE_6).abs() < 0.5);
    assert!(
        (f(card.origin.y) - tokens::SPACE_6).abs() < 0.5,
        "the card starts at space.6"
    );
    assert!(
        (f(help.size.height) - tokens::TYPE_FOOTNOTE.line).abs() < 0.5,
        "the help text is one line"
    );
    assert!((f(card.size.width) - (WINDOW_WIDTH - 2.0 * tokens::SPACE_6)).abs() < 0.5);
    // Everything ends `space.6` above the window's bottom edge, give or take the 4 pt grid.
    let bottom = f(card.origin.y) + f(card.size.height);
    assert!(
        bottom + tokens::SPACE_6 <= WINDOW_HEIGHT + 0.5
            && bottom + tokens::SPACE_6 >= WINDOW_HEIGHT - 4.0,
        "the card ends at {bottom} in a {WINDOW_HEIGHT} pt window"
    );
    // The control sits at the trailing edge of its row, inside the card padding (the segment is
    // inset in its track by `space.0.5`).
    let rect = |id: &str| rects.all().iter().find(|(k, _)| k == id).expect(id).1;
    let last = rect("settings-theme-2");
    assert!(f(last.size.height) >= tokens::SIZE_CONTROL_REGULAR - 0.5);
    let right_gap =
        f(theme.origin.x) + f(theme.size.width) - (f(last.origin.x) + f(last.size.width));
    assert!(
        (right_gap - (tokens::SPACE_4 + tokens::SPACE_0_5)).abs() < 1.0,
        "control ends {right_gap} pt from the row edge"
    );
    // The thumb track is centred in the row.
    let mid = f(theme.origin.y) + f(theme.size.height) / 2.0;
    let seg_mid = f(last.origin.y) + f(last.size.height) / 2.0;
    assert!((mid - seg_mid).abs() < 1.0);
}

/// New colours alone (the Mac went dark under System) repaint the page: the same choice, other
/// colours.
#[gpui::test]
fn set_look_applies_new_colours_for_the_same_choice(cx: &mut TestAppContext) {
    let o = open(cx, ThemeChoice::System, Scheme::Light);
    let dark = colors(Scheme::Dark);
    assert_ne!(o.view.read_with(o.vcx, |v, _| *v.colors()), dark);
    o.view
        .update(o.vcx, |v, cx| v.set_look(ThemeChoice::System, dark, cx));
    assert_eq!(o.view.read_with(o.vcx, |v, _| *v.colors()), dark);
    assert!(o.events.borrow().is_empty());
}
