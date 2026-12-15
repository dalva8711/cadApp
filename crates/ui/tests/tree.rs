//! Sidebar tree tests (task 2.23): goldens for the typical, empty and error fixtures (plus the
//! interaction states and long labels) in both themes, the accessibility tree (level, expanded,
//! selected, the failed-to-build wording), clicks with modifiers, the disclosure chevron, and
//! arrow-key navigation through a stand-in sidebar region.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test tree`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::cast_precision_loss
)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use cad_ui::model::fixtures::Fixture;
use cad_ui::model::{ItemIcon, RowKey, RowState, SelectMode, TreeEvent, TreeModel, TreeRow};
use cad_ui::theme::{self, Colors};
use cad_ui::tokens::{self, Material};
use cad_ui::tree::{ROW_HEIGHT, Tree};
use cad_ui::widgets;
use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, Modifiers,
    ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _, TestAppContext,
    VisualTestContext, Window, div, point, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
};

const SIZE: (f32, f32) = (240.0, 400.0);

/// A stand-in for the sidebar region: the sidebar surface, a focus handle that is a Tab stop,
/// and the tree's key handler, as the shell wires them. It applies the events it gets the way a
/// plain single-selection owner would, so a second key press sees the result of the first.
struct TreeFx {
    colors: Colors,
    model: TreeModel,
    focus: FocusHandle,
    events: Rc<RefCell<Vec<TreeEvent>>>,
    /// Keys that bubbled past the tree to an ancestor.
    leaked: Rc<RefCell<Vec<String>>>,
}

impl TreeFx {
    fn new(scheme: Scheme, model: TreeModel, cx: &mut Context<Self>) -> Self {
        Self {
            colors: theme::colors(scheme == Scheme::Dark, Material::Opaque),
            model,
            focus: cx.focus_handle(),
            events: Rc::default(),
            leaked: Rc::default(),
        }
    }

    fn apply(&mut self, event: &TreeEvent) {
        self.events.borrow_mut().push(event.clone());
        match event {
            TreeEvent::Select { key, .. } => {
                for row in &mut self.model.rows {
                    row.selected = &row.key == key;
                }
                self.model.primary = Some(key.clone());
            }
            TreeEvent::Toggle { key, expanded } => {
                if let Some(row) = self.model.rows.iter_mut().find(|r| &r.key == key) {
                    row.expanded = Some(*expanded);
                }
            }
            _ => {}
        }
    }
}

impl Render for TreeFx {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let tree = Tree::new(
            self.colors,
            self.model.clone(),
            self.focus.clone(),
            move |event, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.apply(&event);
                    cx.notify();
                });
            },
        );
        let keys = tree.key_handler();
        let leaked = Rc::clone(&self.leaked);
        div()
            .id("fx-outer")
            .on_key_down(move |e, _, _| leaked.borrow_mut().push(e.keystroke.key.clone()))
            .size_full()
            .child(Self::region(&self.colors, &self.focus, keys, tree))
    }
}

impl TreeFx {
    fn region(
        colors: &Colors,
        focus: &FocusHandle,
        keys: cad_ui::tree::KeyHandler,
        tree: Tree,
    ) -> impl IntoElement {
        div()
            .id("fx-sidebar")
            .role(Role::Region)
            .aria_label("Sidebar")
            .track_focus(&focus.clone().tab_stop(true))
            .tab_group()
            .on_key_down(move |e, w, cx| keys(e, w, cx))
            .size_full()
            .bg(colors.surface_sidebar_opaque)
            .child(tree)
    }
}

fn init(cx: &mut gpui::App, _: Scheme) {
    widgets::init(cx);
}

fn golden_of(name: &str, model: fn() -> TreeModel, force_states: bool) {
    let init = move |cx: &mut gpui::App, s: Scheme| {
        init(cx, s);
        if force_states {
            force(cx, "tree-row-sketch-1", VisualState::Hover);
            force(cx, "tree-row-hole-1", VisualState::Pressed);
        }
    };
    golden::assert_golden(
        "tree",
        name,
        &GoldenSpec::new(SIZE),
        &init,
        &move |s, _, cx| cx.new(|cx| TreeFx::new(s, model(), cx)),
    );
}

fn long_labels() -> TreeModel {
    let mut tree = Fixture::Typical.tree();
    for row in &mut tree.rows {
        row.selected = false;
        match row.key.as_str() {
            "sketch-1" => {
                row.label = "A sketch with an unreasonably long name that cannot fit".into();
            }
            "extrude-1" => {
                row.label = "Extrude of the mounting flange (long)".into();
                row.state = RowState::Error("The sketch isn't closed.".into());
                row.selected = true;
            }
            "hole-1" => row.label = "Countersunk hole for the M3 fastener".into(),
            _ => {}
        }
    }
    tree
}

/// A selected suppressed row: `text.secondary` label and icon, slashed-eye glyph.
fn suppressed_selected() -> TreeModel {
    let mut tree = Fixture::Typical.tree();
    for row in &mut tree.rows {
        row.selected = row.key.as_str() == "chamfer-1";
    }
    tree.primary = Some(RowKey::from("chamfer-1"));
    tree
}

#[test]
fn golden_suppressed_selected() {
    golden_of("suppressed-selected", suppressed_selected, false);
}

#[test]
fn golden_typical() {
    golden_of("typical", || Fixture::Typical.tree(), false);
}

#[test]
fn golden_empty() {
    golden_of("empty", || Fixture::Empty.tree(), false);
}

#[test]
fn golden_error() {
    golden_of("error", || Fixture::Error.tree(), false);
}

/// Hover on one row and pressed on another, over the typical fixture.
#[test]
fn golden_states() {
    golden_of("states", || Fixture::Typical.tree(), true);
}

/// Long labels truncate before the trailing state glyph, which never gets pushed out.
#[test]
fn golden_long_labels() {
    golden_of("long-labels", long_labels, false);
}

// ---------------------------------------------------------------------------------------------
// Interaction

fn window(cx: &mut TestAppContext, model: TreeModel) -> (Entity<TreeFx>, &mut VisualTestContext) {
    cx.update(widgets::init);
    let (view, vcx) = cx.add_window_view(|_, cx| TreeFx::new(Scheme::Light, model, cx));
    vcx.simulate_resize(size(px(SIZE.0), px(SIZE.1)));
    vcx.run_until_parked();
    a11y::activate(vcx);
    (view, vcx)
}

fn events(view: &Entity<TreeFx>, vcx: &mut VisualTestContext) -> Vec<TreeEvent> {
    view.read_with(vcx, |v, _| v.events.borrow().clone())
}

fn select(key: &str, mode: SelectMode) -> TreeEvent {
    TreeEvent::Select {
        key: RowKey::from(key),
        mode,
    }
}

/// The centre of visible row `index` (the header and its margin sit above the first row).
fn row_center(index: usize, depth: usize) -> gpui::Point<gpui::Pixels> {
    let header = tokens::SPACE_2 + tokens::SIZE_CONTROL_SMALL;
    point(
        px(100.0 + 16.0 * depth as f32),
        px(header + ROW_HEIGHT * index as f32 + ROW_HEIGHT / 2.0),
    )
}

#[gpui::test]
fn rows_expose_level_expanded_selected_and_a_named_tree(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Fixture::Typical.tree());
    let tree = a11y::tree(vcx);
    a11y::assert_a11y(&tree, "Tree", "Parts and features", &State::default());
    // Level and expanded state are in the label (accesskit_macos exposes neither) and on the node.
    a11y::assert_a11y(
        &tree,
        "TreeItem",
        "Bodies, expanded, level 1",
        &State {
            expanded: Some(true),
            selected: Some(false),
            ..State::default()
        },
    );
    a11y::assert_a11y(
        &tree,
        "TreeItem",
        "Extrude 1, level 3",
        &State {
            selected: Some(true),
            ..State::default()
        },
    );
    for label in [
        "Origin, level 1",
        "Sketch 2, made by Claude, level 2",
        "Bracket, expanded, level 2",
        "Chamfer 1, suppressed, level 3",
    ] {
        assert!(tree.find("TreeItem", label).is_some(), "{label}");
    }
    a11y::assert_no_unlabeled(&tree);
    // The primary row is the active descendant while the region has focus.
    let focus = view.read_with(vcx, |v, _| v.focus.clone());
    vcx.update(|w, cx| w.focus(&focus, cx));
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    let tree = a11y::tree(vcx);
    assert_eq!(
        tree.active_descendant().as_deref(),
        Some("TreeItem:Extrude 1, level 3")
    );
    // The native level attribute too (the label is the macOS fallback).
    let (_, node) = tree
        .find("TreeItem", "Extrude 1, level 3")
        .expect("extrude row");
    assert_eq!(node["aria"]["level"].as_u64(), Some(3));
}

#[gpui::test]
fn a_failed_row_says_so_in_words_and_carries_the_message(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Fixture::Error.tree());
    let tree = a11y::tree(vcx);
    let (_, node) = tree
        .find("TreeItem", "Fillet 1, failed to build, level 3")
        .expect("the failed row is named with the word, not only a colour");
    assert_eq!(
        node["aria"]["description"].as_str(),
        Some(cad_ui::model::fixtures::FILLET_ERROR)
    );
    // "Sketches" is collapsed in this fixture: its children are not in the tree at all.
    assert!(
        tree.find("TreeItem", "Sketches, collapsed, level 1")
            .is_some()
    );
    assert!(tree.find("TreeItem", "Sketch 1, level 2").is_none());
}

#[gpui::test]
fn the_empty_tree_shows_its_message_and_no_tree_role(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Fixture::Empty.tree());
    let tree = a11y::tree(vcx);
    assert!(tree.find("Label", "No parts yet").is_some());
    assert!(tree.find("Tree", "Parts and features").is_none());
}

#[gpui::test]
fn clicking_selects_with_the_modifier_chosen_mode_and_focuses_the_region(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Fixture::Typical.tree());
    // Row 0 is "Origin"; rows are 24 pt apart.
    vcx.simulate_click(row_center(0, 0), Modifiers::none());
    vcx.simulate_click(row_center(2, 1), Modifiers::shift());
    vcx.simulate_click(row_center(3, 1), Modifiers::command());
    assert_eq!(
        events(&view, vcx),
        [
            select("origin", SelectMode::Replace),
            select("sketch-1", SelectMode::Extend),
            select("sketch-2", SelectMode::Toggle),
        ]
    );
    // A row press puts keyboard focus on the sidebar region, so the arrows work at once.
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("Region:Sidebar"));
}

#[gpui::test]
fn the_disclosure_chevron_toggles_without_selecting(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Fixture::Typical.tree());
    // "Sketches" is row 1 at depth 0: its chevron sits at x = 4 + 8 + 8.
    let at = point(px(20.0), row_center(1, 0).y);
    vcx.simulate_click(at, Modifiers::none());
    assert_eq!(
        events(&view, vcx),
        [TreeEvent::Toggle {
            key: RowKey::from("sketches"),
            expanded: false
        }]
    );
    let tree = a11y::tree(vcx);
    assert!(
        tree.find("TreeItem", "Sketches, collapsed, level 1")
            .is_some()
    );
    assert!(
        tree.find("TreeItem", "Sketch 1, level 2").is_none(),
        "its children are gone"
    );
    assert_eq!(tree.focus().as_deref(), Some("Region:Sidebar"));
}

/// Arrows act on the region's focus; each press emits one event and the next press continues
/// from the new row.
#[gpui::test]
fn arrow_keys_walk_the_tree_and_expand_and_collapse(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Fixture::Typical.tree());
    let focus = view.read_with(vcx, |v, _| v.focus.clone());
    vcx.update(|w, cx| w.focus(&focus, cx));
    vcx.run_until_parked();
    // The cursor starts on "Extrude 1". The fifth press collapses "Bracket" and the sixth is a
    // no-op (it is now the last visible row), which must emit nothing.
    for key in [
        "down",
        "down",
        "up",
        "left",
        "left",
        "shift-down",
        "home",
        "end",
        "right",
        "shift-up",
    ] {
        vcx.simulate_keystrokes(key);
        vcx.run_until_parked();
    }
    let toggle = |k: &str, expanded| TreeEvent::Toggle {
        key: RowKey::from(k),
        expanded,
    };
    assert_eq!(
        events(&view, vcx),
        [
            select("fillet-1", SelectMode::Replace),
            select("chamfer-1", SelectMode::Replace),
            select("fillet-1", SelectMode::Replace),
            select("body-1", SelectMode::Replace), // left from a leaf: to its parent
            toggle("body-1", false),               // left on an expanded row: collapse
            select("origin", SelectMode::Replace), // home
            select("body-1", SelectMode::Replace), // end (the last visible row)
            toggle("body-1", true),                // right on a collapsed row: expand
            select("bodies", SelectMode::Extend),  // shift-up
        ]
    );
}

/// Keys with a command or control held are not the tree's, and Tab is untouched.
#[gpui::test]
fn modified_arrows_and_other_keys_are_left_alone(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Fixture::Typical.tree());
    let focus = view.read_with(vcx, |v, _| v.focus.clone());
    vcx.update(|w, cx| w.focus(&focus, cx));
    for key in ["cmd-down", "ctrl-up", "alt-down", "a", "enter"] {
        vcx.simulate_keystrokes(key);
        vcx.run_until_parked();
    }
    assert_eq!(events(&view, vcx).len(), 0);
    // Every other key (and a modified arrow) bubbles on to the ancestors.
    let leaked = view.read_with(vcx, |v, _| v.leaked.borrow().clone());
    assert_eq!(leaked, ["down", "up", "down", "a", "enter"]);
}

/// The tree consumes its own keys, even an arrow that does nothing (Up on the first row), so
/// they never reach ancestors that might scroll or move focus.
#[gpui::test]
fn the_trees_own_keys_do_not_bubble(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Fixture::Typical.tree());
    let focus = view.read_with(vcx, |v, _| v.focus.clone());
    vcx.update(|w, cx| w.focus(&focus, cx));
    for key in ["home", "up", "down", "right", "end", "down"] {
        vcx.simulate_keystrokes(key);
        vcx.run_until_parked();
    }
    let leaked = view.read_with(vcx, |v, _| v.leaked.borrow().len());
    assert_eq!(leaked, 0);
}

/// A tall tree scrolls, and moving the cursor to the last row scrolls it into view.
#[gpui::test]
fn a_long_tree_scrolls_the_cursor_into_view(cx: &mut TestAppContext) {
    let mut rows = vec![TreeRow::branch("all", 0, "All", ItemIcon::Folder, true)];
    rows.extend(
        (0..40).map(|i| TreeRow::leaf(format!("r{i}"), 1, format!("Row {i}"), ItemIcon::Body)),
    );
    let model = TreeModel {
        rows,
        primary: Some(RowKey::from("r0")),
    };
    let (view, vcx) = window(cx, model);
    let focus = view.read_with(vcx, |v, _| v.focus.clone());
    vcx.update(|w, cx| w.focus(&focus, cx));
    vcx.simulate_keystrokes("end");
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    // The last row is on screen: clicking where the last row must now be selects it.
    let bottom = point(px(100.0), px(SIZE.1 - 8.0 - ROW_HEIGHT / 2.0));
    vcx.simulate_click(bottom, Modifiers::none());
    let last = events(&view, vcx).pop();
    assert_eq!(last, Some(select("r39", SelectMode::Replace)));
}

/// A label that is cut off on screen is never cut off in the accessibility name.
#[gpui::test]
fn the_accessible_name_of_a_truncated_row_is_the_whole_label(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, long_labels());
    let tree = a11y::tree(vcx);
    for name in [
        "A sketch with an unreasonably long name that cannot fit, level 2",
        "Extrude of the mounting flange (long), failed to build, level 3",
        "Countersunk hole for the M3 fastener, made by Claude, level 3",
    ] {
        assert!(tree.find("TreeItem", name).is_some(), "{name}");
    }
}
