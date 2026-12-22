//! Command palette tests (task 2.30): goldens (results, a dimmed row with its reason, no match)
//! in both themes; typing filters; the arrows move over rows that can run and wrap; Return runs
//! the highlighted command; Escape and a click on the scrim dismiss; a click on a dimmed row does
//! nothing; Tab keeps focus in the field; and the accessibility roles.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test palette`.
//! Debug builds only (the golden harness uses `cfg(debug_assertions)` hooks).
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::needless_pass_by_value,
    clippy::assert_is_empty,
    clippy::too_many_lines,
    unused_imports
)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use cad_ui::palette::{CommandPalette, PaletteEvent, PaletteItem, Step};
use cad_ui::theme::{self, Colors};
use cad_ui::tokens::{self, Material};
use cad_ui::widgets::{self, Glyph};
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Subscription, TestAppContext, VisualTestContext, Window, div, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
};

const SIZE: (f32, f32) = (720.0, 520.0);

type Events = Rc<RefCell<Vec<PaletteEvent>>>;

fn items() -> Vec<PaletteItem> {
    let row = |id: &'static str,
               title: &'static str,
               group: &'static str,
               glyph: Option<Glyph>,
               keys: Option<&'static str>,
               kw: &[&'static str]| {
        let mut item = PaletteItem::new(id, title, group);
        item.glyph = glyph;
        item.shortcut = keys.map(Into::into);
        item.keywords = kw.iter().map(|k| (*k).into()).collect();
        item
    };
    let later = |mut item: PaletteItem| {
        item.unavailable = Some("Available in a later version".into());
        item
    };
    // The order the app lists them in with an empty query (commands/palette.rs).
    vec![
        row(
            "view.toggle_sidebar",
            "Toggle sidebar",
            "View",
            Some(Glyph::SidebarToggle),
            Some("⌃⌘S"),
            &["panel"],
        ),
        row(
            "view.toggle_inspector",
            "Toggle inspector",
            "View",
            Some(Glyph::InspectorToggle),
            Some("⌥⌘I"),
            &["panel"],
        ),
        row(
            "view.zoom_to_fit",
            "Zoom to fit",
            "View",
            None,
            Some("⌘0"),
            &["camera"],
        ),
        row(
            "app.theme_system",
            "System",
            "Appearance",
            Some(Glyph::System),
            None,
            &["theme", "automatic"],
        ),
        row(
            "app.theme_light",
            "Light",
            "Appearance",
            Some(Glyph::Light),
            None,
            &["theme", "light mode"],
        ),
        row(
            "app.theme_dark",
            "Dark",
            "Appearance",
            Some(Glyph::Dark),
            None,
            &["theme", "dark mode"],
        ),
        row(
            "window.focus_next_region",
            "Focus next region",
            "Window",
            None,
            Some("F6"),
            &["focus"],
        ),
        row("app.about", "About cadApp", "App", None, None, &["version"]),
        row(
            "app.settings",
            "Settings…",
            "App",
            None,
            Some("⌘,"),
            &["preferences"],
        ),
        later(row(
            "sketch.new",
            "New sketch",
            "Model",
            Some(Glyph::Sketch),
            None,
            &["draw"],
        )),
        later(row(
            "feature.extrude",
            "Extrude",
            "Model",
            Some(Glyph::Extrude),
            None,
            &["pull"],
        )),
        later(row(
            "feature.revolve",
            "Revolve",
            "Model",
            Some(Glyph::Revolve),
            None,
            &[],
        )),
        later(row(
            "export.stl",
            "Export as STL…",
            "Export",
            Some(Glyph::Export),
            None,
            &["slicer"],
        )),
    ]
}

struct Host {
    palette: Entity<CommandPalette>,
    /// A Tab stop in the window behind the palette: Tab must never reach it.
    behind: gpui::FocusHandle,
    colors: Colors,
    _subscription: Subscription,
}

impl Host {
    fn new(
        scheme: Scheme,
        query: &str,
        events: Events,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dark = scheme == Scheme::Dark;
        theme::apply_theme(dark, Material::Opaque, window, cx);
        let colors = theme::colors(dark, Material::Opaque);
        let palette = cx.new(|cx| CommandPalette::new(items(), colors, window, cx));
        if !query.is_empty() {
            palette.update(cx, |p, cx| p.set_query(query, window, cx));
        }
        palette.update(cx, |p, cx| p.focus_input(window, cx));
        let subscription = cx.subscribe(&palette, move |_, _, event: &PaletteEvent, _| {
            events.borrow_mut().push(event.clone());
        });
        Self {
            palette,
            behind: cx.focus_handle().tab_stop(true),
            colors,
            _subscription: subscription,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        // Some window content behind the scrim, so the golden shows the dimming.
        div()
            .size_full()
            .relative()
            .bg(c.surface_window)
            .child(
                div()
                    .size_full()
                    .p(px(tokens::SPACE_6))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_2))
                    .text_color(c.text_primary)
                    .child("Parts")
                    .child("Bodies")
                    .child(
                        div()
                            .id("behind")
                            .track_focus(&self.behind)
                            .child("Extrude 1"),
                    ),
            )
            .child(self.palette.clone())
    }
}

fn init(cx: &mut gpui::App, _: Scheme) {
    widgets::init(cx);
    cx.set_reduce_motion(true);
}

fn golden_of(name: &str, query: &'static str) {
    golden::assert_golden(
        "palette",
        name,
        &GoldenSpec::new(SIZE),
        &init,
        &move |s, window, cx| {
            let events: Events = Rc::default();
            let view = cx.new(|cx| Host::new(s, query, events, window, cx));
            cx.new(|cx| widgets::Root::new(view, window, cx))
        },
    );
}

#[test]
fn golden_results() {
    golden_of("results", "");
}

/// Scrolled to the last command that can run: whole rows, and the thumb has moved down.
#[test]
fn golden_scrolled() {
    golden::assert_golden(
        "palette",
        "scrolled",
        &GoldenSpec::new(SIZE),
        &init,
        &|s, window, cx| {
            let view = cx.new(|cx| {
                let host = Host::new(s, "", Rc::default(), window, cx);
                host.palette.update(cx, |p, cx| {
                    for _ in 0..8 {
                        p.move_selection(Step::Next, cx);
                    }
                });
                host
            });
            cx.new(|cx| widgets::Root::new(view, window, cx))
        },
    );
}

/// "ex" lists Extrude and Export as STL (both dimmed, each with its reason) and highlights the
/// first row that can run.
#[test]
fn golden_dimmed_row() {
    golden_of("dimmed", "ex");
}

#[test]
fn golden_no_match() {
    golden_of("empty", "zzzq");
}

/// A query that matches only the Appearance trio, one of them by a keyword.
#[test]
fn golden_query_dark() {
    golden_of("query", "dark");
}

// ---------------------------------------------------------------------------------------------
// Behaviour

struct Open<'a> {
    host: Entity<Host>,
    events: Events,
    vcx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Open<'_> {
    cx.update(widgets::init);
    let events: Events = Rc::default();
    let log = Rc::clone(&events);
    let slot = Rc::new(RefCell::new(None));
    let out = Rc::clone(&slot);
    let (_root, vcx) = cx.add_window_view(move |window, cx| {
        let host = cx.new(|cx| Host::new(Scheme::Light, "", log, window, cx));
        *out.borrow_mut() = Some(host.clone());
        widgets::Root::new(host, window, cx)
    });
    let host = slot.borrow_mut().take().expect("host");
    vcx.simulate_resize(size(px(SIZE.0), px(SIZE.1)));
    vcx.update(|w, _| w.activate_window());
    a11y::activate(vcx);
    vcx.run_until_parked();
    Open { host, events, vcx }
}

impl Open<'_> {
    fn palette(&self) -> Entity<CommandPalette> {
        self.host.read_with(&*self.vcx, |h, _| h.palette.clone())
    }

    fn ids(&self) -> Vec<String> {
        self.palette()
            .read_with(&*self.vcx, |p, _| p.visible_ids())
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn selected(&self) -> Option<String> {
        self.palette()
            .read_with(&*self.vcx, |p, _| p.selected_id())
            .map(|s| s.to_string())
    }

    fn type_text(&mut self, text: &str) {
        self.vcx.simulate_input(text);
        self.vcx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.vcx.simulate_keystrokes(keys);
        self.vcx.run_until_parked();
    }

    fn events(&self) -> Vec<PaletteEvent> {
        self.events.borrow().clone()
    }
}

#[gpui::test]
fn the_search_field_has_focus_and_every_command_is_listed(cx: &mut TestAppContext) {
    let o = open(cx);
    assert_eq!(o.ids().len(), items().len());
    assert_eq!(
        o.selected().as_deref(),
        Some("view.toggle_sidebar"),
        "first row"
    );
    let tree = a11y::tree(o.vcx);
    assert!(
        tree.focus().is_some_and(|f| f.starts_with("TextInput")),
        "{:?}",
        tree.focus()
    );
}

#[gpui::test]
fn typing_filters_and_ranks(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.type_text("dark");
    assert_eq!(o.ids(), ["app.theme_dark"]);
    assert_eq!(o.selected().as_deref(), Some("app.theme_dark"));
    // Editing the text re-ranks: "theme" finds the three appearance commands by keyword, in
    // registry order.
    let palette = o.palette();
    palette.update_in(o.vcx, |p, window, cx| p.set_query("theme", window, cx));
    o.vcx.run_until_parked();
    assert_eq!(
        o.ids(),
        ["app.theme_system", "app.theme_light", "app.theme_dark"]
    );
    // A title match outranks a keyword match: "light" is the Light title; the others have no
    // such keyword.
    palette.update_in(o.vcx, |p, window, cx| p.set_query("light", window, cx));
    o.vcx.run_until_parked();
    assert_eq!(o.ids().first().map(String::as_str), Some("app.theme_light"));
}

#[gpui::test]
fn the_arrows_skip_dimmed_rows_and_wrap(cx: &mut TestAppContext) {
    let mut o = open(cx);
    assert_eq!(o.selected().as_deref(), Some("view.toggle_sidebar"));
    o.keys("down");
    assert_eq!(o.selected().as_deref(), Some("view.toggle_inspector"));
    o.keys("up");
    assert_eq!(o.selected().as_deref(), Some("view.toggle_sidebar"));
    // Up from the first row wraps to the last row that can run, past the four dimmed rows.
    o.keys("up");
    assert_eq!(o.selected().as_deref(), Some("app.settings"));
    o.keys("up");
    assert_eq!(o.selected().as_deref(), Some("app.about"));
    // Down passes over the dimmed rows and wraps to the top.
    o.keys("down");
    assert_eq!(o.selected().as_deref(), Some("app.settings"));
    o.keys("down");
    assert_eq!(
        o.selected().as_deref(),
        Some("view.toggle_sidebar"),
        "wraps back"
    );
}

#[gpui::test]
fn return_runs_the_highlighted_command_once(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.type_text("dark");
    o.keys("enter");
    assert_eq!(o.events(), [PaletteEvent::Run("app.theme_dark".into())]);
}

#[gpui::test]
fn return_on_a_dimmed_row_does_nothing(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.type_text("extrude");
    assert_eq!(o.ids().first().map(String::as_str), Some("feature.extrude"));
    assert_eq!(
        o.selected(),
        None,
        "a row that can't run is never highlighted"
    );
    o.keys("enter");
    assert!(o.events().is_empty());
}

#[gpui::test]
fn return_with_no_results_does_nothing(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.type_text("zzzq");
    assert!(o.ids().is_empty());
    o.keys("enter");
    assert!(o.events().is_empty());
}

#[gpui::test]
fn escape_dismisses(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.keys("escape");
    assert_eq!(o.events(), [PaletteEvent::Dismiss]);
}

#[gpui::test]
fn a_click_on_the_scrim_dismisses_and_one_on_the_panel_does_not(cx: &mut TestAppContext) {
    let o = open(cx);
    let panel = o.vcx.debug_bounds("palette-panel").expect("panel");
    // The search field (the top of the panel), not a row.
    let inside = gpui::point(panel.origin.x + px(200.0), panel.origin.y + px(20.0));
    o.vcx.simulate_click(inside, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert!(o.events().is_empty(), "{:?}", o.events());
    let outside = gpui::point(px(10.0), px(SIZE.1 - 10.0));
    assert!(!panel.contains(&outside));
    o.vcx.simulate_click(outside, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(o.events(), [PaletteEvent::Dismiss]);
}

fn set_query(o: &mut Open<'_>, text: &'static str) {
    let palette = o.palette();
    palette.update_in(o.vcx, |p, window, cx| p.set_query(text, window, cx));
    o.vcx.run_until_parked();
}

#[gpui::test]
fn a_click_runs_a_row_that_can_run_and_ignores_a_dimmed_one(cx: &mut TestAppContext) {
    let mut o = open(cx);
    set_query(&mut o, "sketch");
    assert_eq!(o.ids(), ["sketch.new"]);
    let at = o.vcx.debug_bounds("palette-row-0").expect("row").center();
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert!(o.events().is_empty(), "a dimmed row ran: {:?}", o.events());
    set_query(&mut o, "dark");
    let at = o.vcx.debug_bounds("palette-row-0").expect("row").center();
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(o.events(), [PaletteEvent::Run("app.theme_dark".into())]);
}

/// Tab and Shift-Tab never reach the Tab stop behind the palette: the field keeps focus.
#[gpui::test]
fn tab_keeps_focus_in_the_search_field(cx: &mut TestAppContext) {
    let mut o = open(cx);
    for key in ["tab", "shift-tab", "tab", "tab"] {
        o.keys(key);
        o.vcx.update(|w, _| w.refresh());
        o.vcx.run_until_parked();
        let tree = a11y::tree(o.vcx);
        assert!(
            tree.focus().is_some_and(|f| f.starts_with("TextInput")),
            "{key}: focus is {:?}",
            tree.focus()
        );
    }
}

#[gpui::test]
fn accessibility_roles_names_and_states(cx: &mut TestAppContext) {
    let o = open(cx);
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(&tree, "Dialog", "Command palette", &State::default());
    a11y::assert_a11y(&tree, "ListBox", "Commands", &State::default());
    a11y::assert_a11y(
        &tree,
        "ListBoxOption",
        "Toggle sidebar",
        &State {
            selected: Some(true),
            ..State::default()
        },
    );
    a11y::assert_a11y(
        &tree,
        "ListBoxOption",
        "Toggle inspector",
        &State {
            selected: Some(false),
            ..State::default()
        },
    );
    a11y::assert_a11y(&tree, "TextInput", "Search commands", &State::default());
    a11y::assert_no_unlabeled(&tree);
}

/// The live region says how many commands match and which is highlighted; with nothing matching
/// it is the visible "No commands match".
#[gpui::test]
fn the_live_region_announces_count_and_highlight(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let refreshed = |o: &mut Open<'_>| {
        o.vcx.update(|w, _| w.refresh());
        o.vcx.run_until_parked();
        a11y::tree(o.vcx)
    };
    let tree = refreshed(&mut o);
    assert!(
        tree.find("Status", "13 commands, Toggle sidebar").is_some(),
        "count and highlight announced"
    );
    set_query(&mut o, "zzzq");
    let tree = refreshed(&mut o);
    assert!(
        tree.find("Status", "No commands match").is_some(),
        "empty state announced"
    );
}

/// The scroll thumb: none when everything fits, at the ends when scrolled to the ends, and never
/// outside the list or shorter than its minimum.
#[test]
fn the_scroll_thumb_follows_the_list() {
    use cad_ui::palette::{THUMB_MIN, scroll_thumb};
    assert_eq!(scroll_thumb(256.0, 256.0, 0.0), None);
    assert_eq!(scroll_thumb(256.0, 0.0, 0.0), None);
    assert_eq!(scroll_thumb(0.0, 100.0, 0.0), None);
    let (top, height) = scroll_thumb(256.0, 512.0, 0.0).expect("overflows");
    assert!(top.abs() < 1e-3 && (height - 128.0).abs() < 1e-3);
    let (top, height) = scroll_thumb(256.0, 512.0, 256.0).expect("overflows");
    assert!((top + height - 256.0).abs() < 1e-3);
    for (content, scrolled) in [(100_000.0, 5.0), (300.0, -40.0), (300.0, 900.0)] {
        let (top, height) = scroll_thumb(256.0, content, scrolled).expect("overflows");
        assert!(height >= THUMB_MIN && top >= 0.0 && top + height <= 256.001);
    }
}
