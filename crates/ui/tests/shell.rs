//! Window shell tests (task 2.18): goldens at 960x600 and 1440x900 in both themes (the viewport is
//! masked: its pixels come from the Metal layer, which the headless capture does not draw), a
//! layout test that no region overlaps at the minimum size, the Tab order, landmarks, and the
//! resize handles.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test shell`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use cad_ui::inspector::InspectorPanel;
use cad_ui::model::fixtures::Fixture;
use cad_ui::model::{RowKey, SelectMode, TreeEvent, TreeModel};
use cad_ui::shell::{
    self, Layout, LayoutRequest, Panel, PanelIntent, Region, RegionBounds, Shell, ShellEvent,
    ShellFocus,
};
use cad_ui::theme;
use cad_ui::timeline::Timeline;
use cad_ui::tokens::{self, Material};
use cad_ui::toolbar::HitRects;
use cad_ui::tree::Tree;
use cad_ui::widgets;
use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, Modifiers,
    MouseButton, Render, Role, StatefulInteractiveElement as _, Styled as _, TestAppContext,
    Window, div, point, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
    toolbar_fx::ToolbarFx,
};

/// The fixture window: the real `Shell` with fixture view models in every region and a plain
/// stand-in for the viewport host (a focus-tracking region with the viewport's tab index).
struct ShellFx {
    dark: bool,
    fixture: Fixture,
    sidebar: PanelIntent,
    inspector: PanelIntent,
    timeline: PanelIntent,
    focus: ShellFocus,
    viewport_focus: FocusHandle,
    bounds: RegionBounds,
    fx: ToolbarFx,
    events: Rc<RefCell<Vec<ShellEvent>>>,
    tree: TreeModel,
    tree_events: Rc<RefCell<Vec<TreeEvent>>>,
    inspector_panel: Entity<InspectorPanel>,
}

#[derive(Clone, Copy)]
struct Setup {
    fixture: Fixture,
    sidebar: PanelIntent,
    inspector: PanelIntent,
    timeline: PanelIntent,
}

impl Setup {
    const AUTO: Self = Self {
        fixture: Fixture::Typical,
        sidebar: PanelIntent::Auto,
        inspector: PanelIntent::Auto,
        timeline: PanelIntent::Auto,
    };
    const OPEN: Self = Self {
        fixture: Fixture::Typical,
        sidebar: PanelIntent::Open,
        inspector: PanelIntent::Open,
        timeline: PanelIntent::Open,
    };
}

impl ShellFx {
    fn new(
        scheme: Scheme,
        setup: Setup,
        bounds: RegionBounds,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dark = scheme == Scheme::Dark;
        theme::apply_theme(dark, Material::Opaque, window, cx);
        let colors = theme::colors(dark, Material::Opaque);
        let inspector_panel = cx.new(|cx| {
            let mut panel = InspectorPanel::new(colors);
            panel.set_model(setup.fixture.inspector(), colors, window, cx);
            panel
        });
        Self {
            inspector_panel,
            dark,
            fixture: setup.fixture,
            sidebar: setup.sidebar,
            inspector: setup.inspector,
            timeline: setup.timeline,
            focus: ShellFocus {
                toolbar: cx.focus_handle(),
                sidebar: cx.focus_handle(),
                inspector: cx.focus_handle(),
                timeline: cx.focus_handle(),
                timeline_header: cx.focus_handle(),
            },
            viewport_focus: cx.focus_handle(),
            bounds,
            fx: {
                let fx = ToolbarFx::default();
                fx.theme.set(if dark { 2 } else { 1 });
                fx
            },
            events: Rc::default(),
            tree: setup.fixture.tree(),
            tree_events: Rc::default(),
        }
    }

    /// Applies a tree event the way a single-selection owner would.
    fn apply_tree_event(&mut self, event: &TreeEvent) {
        self.tree_events.borrow_mut().push(event.clone());
        match event {
            TreeEvent::Select { key, .. } => {
                for row in &mut self.tree.rows {
                    row.selected = &row.key == key;
                }
                self.tree.primary = Some(key.clone());
            }
            TreeEvent::Toggle { key, expanded } => {
                if let Some(row) = self.tree.rows.iter_mut().find(|r| &r.key == key) {
                    row.expanded = Some(*expanded);
                }
            }
            _ => {}
        }
    }

    fn layout(&self, window: &Window) -> Layout {
        let s = window.viewport_size();
        Layout::compute(LayoutRequest {
            window: (f32::from(s.width), f32::from(s.height)),
            sidebar: self.sidebar,
            inspector: self.inspector,
            timeline: self.timeline,
            sidebar_width: tokens::SIDEBAR_WIDTH,
            inspector_width: tokens::INSPECTOR_WIDTH,
        })
    }
}

impl Render for ShellFx {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::colors(self.dark, Material::Opaque);
        let weak = cx.weak_entity();
        let tree = Tree::new(
            colors,
            self.tree.clone(),
            self.focus.sidebar.clone(),
            move |event, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.apply_tree_event(&event);
                    cx.notify();
                });
            },
        );
        let keys = tree.key_handler();
        let layout = self.layout(window);
        let events = Rc::clone(&self.events);
        let leading = self
            .fx
            .leading(&colors, window, layout.is_open(Panel::Sidebar));
        let trailing = self.fx.trailing(&colors, layout.is_open(Panel::Inspector));
        let viewport = div()
            .id("fx-viewport")
            .role(Role::Region)
            .aria_label(Region::Viewport.label())
            .track_focus(&shell::viewport_focus(&self.viewport_focus))
            .size_full();
        Shell::new(
            colors,
            "Untitled",
            layout,
            self.focus.clone(),
            self.bounds.clone(),
            Rc::new(move |e, _, _| events.borrow_mut().push(e)),
        )
        .toolbar(leading)
        .toolbar_trailing(trailing)
        .viewport(viewport)
        .sidebar_keys(keys)
        .sidebar(tree)
        .inspector(self.inspector_panel.clone())
        .timeline(Timeline::new(colors, self.fixture.timeline()))
    }
}

fn init(cx: &mut gpui::App, _: Scheme) {
    widgets::init(cx);
}

/// The layout the fixture will compute at `size` (the same arithmetic the view uses).
fn layout_for(size: (f32, f32), setup: Setup) -> Layout {
    Layout::compute(LayoutRequest {
        window: size,
        sidebar: setup.sidebar,
        inspector: setup.inspector,
        timeline: setup.timeline,
        sidebar_width: tokens::SIDEBAR_WIDTH,
        inspector_width: tokens::INSPECTOR_WIDTH,
    })
}

fn build(
    setup: Setup,
    bounds: &RegionBounds,
) -> impl Fn(Scheme, &mut Window, &mut gpui::App) -> Entity<gpui_component::Root> + '_ {
    move |scheme, window, cx| {
        let view = cx.new(|cx| ShellFx::new(scheme, setup, bounds.clone(), window, cx));
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    }
}

fn spec_for(size: (f32, f32), setup: Setup) -> GoldenSpec {
    let (x, y, w, h) = layout_for(size, setup).viewport_rect();
    GoldenSpec::new(size).masked((x, y, w, h))
}

fn golden_case(name: &str, size: (f32, f32), setup: Setup) {
    let bounds = RegionBounds::default();
    golden::assert_golden(
        "shell",
        name,
        &spec_for(size, setup),
        &init,
        &build(setup, &bounds),
    );
}

#[test]
fn golden_typical_1440x900() {
    golden_case("typical-1440x900", (1440.0, 900.0), Setup::AUTO);
}

#[test]
fn golden_empty_1440x900() {
    golden_case(
        "empty-1440x900",
        (1440.0, 900.0),
        Setup {
            fixture: Fixture::Empty,
            ..Setup::AUTO
        },
    );
}

#[test]
fn golden_error_1440x900() {
    golden_case(
        "error-1440x900",
        (1440.0, 900.0),
        Setup {
            fixture: Fixture::Error,
            ..Setup::AUTO
        },
    );
}

/// At the minimum window the inspector and sidebar have collapsed and the timeline is the strip.
#[test]
fn golden_typical_960x600_collapsed() {
    golden_case("typical-960x600-collapsed", (960.0, 600.0), Setup::AUTO);
}

/// The same window with every panel reopened by the user.
#[test]
fn golden_typical_960x600_open() {
    golden_case("typical-960x600-open", (960.0, 600.0), Setup::OPEN);
}

/// A keyboard focus ring on the sidebar and inspector regions (forced, no real focus).
#[test]
fn golden_region_focus_rings_1440x900() {
    let setup = Setup::AUTO;
    let bounds = RegionBounds::default();
    let init = |cx: &mut gpui::App, s: Scheme| {
        init(cx, s);
        force(cx, "region-sidebar", VisualState::Focus);
        force(cx, "region-timeline", VisualState::Focus);
    };
    golden::assert_golden(
        "shell",
        "focus-rings-1440x900",
        &spec_for((1440.0, 900.0), setup),
        &init,
        &build(setup, &bounds),
    );
}

/// Acceptance: no region overlaps another at the minimum size, in every panel state, and the
/// regions tile the window exactly (no gaps, no stray pixels) with sizes inside their ranges.
#[test]
#[allow(clippy::too_many_lines)]
fn regions_never_overlap_and_tile_the_window() {
    const EPS: f32 = 0.51;
    let combos = [
        (PanelIntent::Auto, PanelIntent::Auto, PanelIntent::Auto),
        (PanelIntent::Open, PanelIntent::Open, PanelIntent::Open),
        (PanelIntent::Open, PanelIntent::Closed, PanelIntent::Closed),
        (PanelIntent::Closed, PanelIntent::Open, PanelIntent::Open),
        (
            PanelIntent::Closed,
            PanelIntent::Closed,
            PanelIntent::Closed,
        ),
    ];
    let sizes = [
        (960.0, 600.0),
        (999.0, 640.0),
        (1000.0, 699.0),
        (1099.0, 700.0),
        (1100.0, 720.0),
        (1440.0, 900.0),
    ];
    for &(w, h) in &sizes {
        for &(sidebar, inspector, timeline) in &combos {
            let setup = Setup {
                fixture: Fixture::Typical,
                sidebar,
                inspector,
                timeline,
            };
            let bounds = RegionBounds::default();
            golden::capture(
                &GoldenSpec::new((w, h)),
                Scheme::Light,
                golden::default_assets(),
                &init,
                &build(setup, &bounds),
            )
            .expect("capture");
            let what = format!("{w}x{h} {sidebar:?}/{inspector:?}/{timeline:?}");
            let regions = bounds.all();
            let get = |r: Region| bounds.get(r);
            let expected = layout_for((w, h), setup);
            assert_eq!(
                regions.len(),
                3 + usize::from(expected.sidebar.is_some())
                    + usize::from(expected.inspector.is_some()),
                "{what}: painted regions {regions:?}"
            );
            // Pairwise: intersection must be empty.
            for (i, (ra, a)) in regions.iter().enumerate() {
                for (rb, b) in regions.iter().skip(i + 1) {
                    let ix = (f32::from(a.right()).min(f32::from(b.right()))
                        - f32::from(a.left()).max(f32::from(b.left())))
                    .max(0.0);
                    let iy = (f32::from(a.bottom()).min(f32::from(b.bottom()))
                        - f32::from(a.top()).max(f32::from(b.top())))
                    .max(0.0);
                    assert!(
                        ix < EPS || iy < EPS,
                        "{what}: {ra:?} {a:?} overlaps {rb:?} {b:?}"
                    );
                }
            }
            // The areas add up to the window, less at most the 1 pt hairline borders (the
            // toolbar's bottom, the sidebar's right and the inspector's left), which lie outside
            // the measured region boxes: no other gaps, and no overlap.
            let area: f32 = regions
                .iter()
                .map(|(_, b)| f32::from(b.size.width) * f32::from(b.size.height))
                .sum();
            let row_h = h - tokens::TOOLBAR_HEIGHT;
            let borders = w
                + row_h * f32::from(u8::from(expected.sidebar.is_some()))
                + row_h * f32::from(u8::from(expected.inspector.is_some()));
            let gap = w * h - area;
            assert!(
                gap > -EPS * (w + h) && gap < borders + EPS * (w + h),
                "{what}: regions cover {area} of {}, the borders explain at most {borders}",
                w * h
            );
            // Sizes inside their ranges, and the layout measured equals the layout computed.
            let toolbar = get(Region::Toolbar).expect("toolbar");
            assert!((f32::from(toolbar.size.height) - tokens::TOOLBAR_HEIGHT).abs() < EPS);
            let vp = get(Region::Viewport).expect("viewport");
            assert!(
                f32::from(vp.size.width) >= shell::VIEWPORT_MIN_WIDTH - EPS,
                "{what}"
            );
            let (ex, ey, ew, eh) = expected.viewport_rect();
            for (got, want) in [
                (f32::from(vp.left()), ex),
                (f32::from(vp.top()), ey),
                (f32::from(vp.size.width), ew),
                (f32::from(vp.size.height), eh),
            ] {
                assert!(
                    (got - want).abs() < EPS,
                    "{what}: viewport {vp:?} vs {expected:?}"
                );
            }
            if let Some(sw) = expected.sidebar {
                let b = get(Region::Sidebar).expect("sidebar");
                assert!(
                    (f32::from(b.size.width) - sw).abs() < EPS,
                    "{what}: sidebar {b:?} want {sw}"
                );
                assert!(
                    (200.0 - EPS..=360.0 + EPS).contains(&f32::from(b.size.width)),
                    "{what}"
                );
            }
            if let Some(iw) = expected.inspector {
                let b = get(Region::Inspector).expect("inspector");
                assert!(
                    (f32::from(b.size.width) - iw).abs() < EPS,
                    "{what}: inspector {b:?} want {iw}"
                );
                assert!(
                    (240.0 - EPS..=400.0 + EPS).contains(&f32::from(b.size.width)),
                    "{what}"
                );
            }
            let t = get(Region::Timeline).expect("timeline");
            assert!(
                (f32::from(t.size.height) - expected.timeline_height()).abs() < EPS,
                "{what}"
            );
        }
    }
}

fn window(
    cx: &mut TestAppContext,
    setup: Setup,
    (w, h): (f32, f32),
) -> (Entity<ShellFx>, &mut gpui::VisualTestContext) {
    cx.update(widgets::init);
    let bounds = RegionBounds::default();
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ShellFx::new(Scheme::Light, setup, bounds, window, cx));
        gpui_component::Root::new(view, window, cx)
    });
    vcx.simulate_resize(size(px(w), px(h)));
    vcx.run_until_parked();
    a11y::activate(vcx);
    let view = root.read_with(vcx, |r, _| r.view().clone());
    let view = view.downcast::<ShellFx>().expect("fixture view");
    (view, vcx)
}

/// Acceptance: Tab goes toolbar, sidebar, viewport, inspector, timeline. The timeline's own
/// header button follows the timeline region, because it sits inside that region's tab group.
#[gpui::test]
fn tab_order_is_toolbar_sidebar_viewport_inspector_timeline(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let order = a11y::tab_order(vcx, 30);
    let want = [
        "Button:Toggle sidebar",
        "Region:Sidebar",
        "Region:Viewport",
        "Region:Inspector",
        // The inspector's own controls come right after its region (task 2.26).
        "TextInput:Distance",
        "RadioButton:One side",
        "TextInput:Taper",
        "Switch:Merge with body",
        "TextInput:Width, read-only",
        "TextInput:Depth, read-only",
        "TextInput:Height, read-only",
        "Region:Timeline",
        "Button:Hide timeline",
    ];
    assert_eq!(order, want.map(str::to_owned));
}

/// Clicking a toolbar button must not pull keyboard focus out of the viewport (so its shortcuts,
/// such as cmd-0, keep working), while Tab still reaches the toolbar.
#[gpui::test]
fn a_toolbar_click_leaves_focus_in_the_viewport(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (view, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let handle = view.read_with(vcx, |v, _| v.viewport_focus.clone());
    vcx.update(|w, cx| w.focus(&handle, cx));
    vcx.run_until_parked();
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("Region:Viewport"));
    let at = rects
        .all()
        .iter()
        .find(|(k, _)| k == "tool-select")
        .expect("select")
        .1
        .center();
    vcx.simulate_click(at, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("Region:Viewport"));
}

/// The collapsed shell keeps a sensible order: hidden panels are not tab stops.
#[gpui::test]
fn tab_order_skips_collapsed_panels(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Setup::AUTO, (960.0, 600.0));
    let order = a11y::tab_order(vcx, 20);
    let want = [
        "Button:Toggle sidebar",
        "Region:Viewport",
        "Region:Timeline",
        "Button:Show timeline",
    ];
    assert_eq!(order, want.map(str::to_owned));
}

#[gpui::test]
fn landmarks_are_labelled_and_nothing_is_unlabeled(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let tree = a11y::tree(vcx);
    for region in Region::ORDER {
        let role = if region == Region::Toolbar {
            "Toolbar"
        } else {
            "Region"
        };
        a11y::assert_a11y(&tree, role, region.label(), &State::default());
    }
    a11y::assert_a11y(&tree, "Button", "Hide timeline", &State::default());
    a11y::assert_no_unlabeled(&tree);
    // The document title is on screen as text.
    assert!(tree.find("Label", "Untitled").is_some());
}

/// Dragging the sidebar handle reports the wanted width; a double-click asks for the default.
#[gpui::test]
fn resize_handle_reports_width_and_double_click_resets(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let none = Modifiers::none();
    let y = px(400.0);
    vcx.simulate_mouse_move(point(px(240.0), y), None, none);
    vcx.simulate_mouse_down(point(px(240.0), y), MouseButton::Left, none);
    for x in [244.0, 256.0, 270.0, 290.0] {
        vcx.simulate_mouse_move(point(px(x), y), MouseButton::Left, none);
    }
    vcx.simulate_mouse_up(point(px(290.0), y), MouseButton::Left, none);
    let events = view.read_with(vcx, |v, _| v.events.borrow().clone());
    let last = events
        .iter()
        .rev()
        .find_map(|e| match e {
            ShellEvent::Resize {
                panel: Panel::Sidebar,
                width,
            } => Some(*width),
            _ => None,
        })
        .expect("a sidebar resize event");
    assert!((last - 290.0).abs() < 0.51, "wanted width {last}");
    // Double-click resets.
    view.read_with(vcx, |v, _| v.events.borrow_mut().clear());
    vcx.simulate_event(gpui::MouseDownEvent {
        position: point(px(240.0), y),
        modifiers: none,
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    let events = view.read_with(vcx, |v, _| v.events.borrow().clone());
    assert!(
        events.contains(&ShellEvent::ResetWidth(Panel::Sidebar)),
        "{events:?}"
    );
}

/// The inspector's handle measures from the right edge.
#[gpui::test]
fn inspector_handle_measures_from_the_right(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let none = Modifiers::none();
    let y = px(400.0);
    let edge = 1440.0 - 280.0;
    vcx.simulate_mouse_move(point(px(edge), y), None, none);
    vcx.simulate_mouse_down(point(px(edge), y), MouseButton::Left, none);
    for x in [edge - 4.0, edge - 20.0, edge - 60.0] {
        vcx.simulate_mouse_move(point(px(x), y), MouseButton::Left, none);
    }
    vcx.simulate_mouse_up(point(px(edge - 60.0), y), MouseButton::Left, none);
    let events = view.read_with(vcx, |v, _| v.events.borrow().clone());
    let last = events
        .iter()
        .rev()
        .find_map(|e| match e {
            ShellEvent::Resize {
                panel: Panel::Inspector,
                width,
            } => Some(*width),
            _ => None,
        })
        .expect("an inspector resize event");
    assert!((last - 340.0).abs() < 0.51, "wanted width {last}");
}

/// The timeline header toggles from a click, and from the keyboard when focused.
#[gpui::test]
fn timeline_header_emits_toggle(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let y = 900.0 - tokens::TIMELINE_HEIGHT + tokens::TIMELINE_HEIGHT_COLLAPSED / 2.0;
    vcx.simulate_click(point(px(700.0), px(y)), Modifiers::none());
    let toggles = |vcx: &mut gpui::VisualTestContext| {
        view.read_with(vcx, |v, _| {
            v.events
                .borrow()
                .iter()
                .filter(|e| **e == ShellEvent::Toggle(Panel::Timeline))
                .count()
        })
    };
    assert_eq!(toggles(vcx), 1, "click");
    let header = view.read_with(vcx, |v, _| v.focus.timeline_header.clone());
    for (n, key) in ["space", "enter"].into_iter().enumerate() {
        vcx.update(|w, cx| header.focus(w, cx));
        vcx.run_until_parked();
        // GPUI turns a key down and the key up that follows into the click.
        let keystroke = gpui::Keystroke::parse(key).expect("keystroke");
        vcx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        vcx.simulate_event(gpui::KeyUpEvent { keystroke });
        assert_eq!(toggles(vcx), 2 + n, "{key} on the focused header");
    }
}

/// A press on a focusable child focuses the child, not the region around it (the region only
/// takes focus from a press on its own empty space).
#[gpui::test]
fn click_focuses_the_child_not_the_region(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let (header, timeline, sidebar) = view.read_with(vcx, |v, _| {
        (
            v.focus.timeline_header.clone(),
            v.focus.timeline.clone(),
            v.focus.sidebar.clone(),
        )
    });
    let y = 900.0 - tokens::TIMELINE_HEIGHT + tokens::TIMELINE_HEIGHT_COLLAPSED / 2.0;
    vcx.simulate_click(point(px(700.0), px(y)), Modifiers::none());
    vcx.update(|w, _| {
        assert!(header.is_focused(w), "the header has focus");
        assert!(!timeline.is_focused(w), "the region handle does not");
    });
    // An empty spot in the sidebar (below its rows) focuses the sidebar region.
    vcx.simulate_click(point(px(100.0), px(700.0)), Modifiers::none());
    vcx.update(|w, _| {
        assert!(
            sidebar.is_focused(w),
            "empty sidebar space focuses the region"
        );
        assert!(!header.is_focused(w));
    });
}

/// With focus on the sidebar region (its one Tab stop), the arrow keys reach the tree through the
/// shell, the selection moves, and the accessibility tree follows: the new row is selected (the
/// active descendant is checked in tests/tree.rs). Keys while another region has focus do nothing.
#[gpui::test]
fn arrow_keys_in_the_sidebar_move_the_selection(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Setup::OPEN, (1440.0, 900.0));
    let events = |vcx: &mut gpui::VisualTestContext| {
        view.read_with(vcx, |v, _| v.tree_events.borrow().clone())
    };
    // Tab to the sidebar region, as a keyboard user would.
    vcx.simulate_keystrokes("tab tab");
    vcx.run_until_parked();
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("Region:Sidebar"));
    vcx.simulate_keystrokes("down");
    vcx.run_until_parked();
    assert_eq!(
        events(vcx),
        [TreeEvent::Select {
            key: RowKey::from("fillet-1"),
            mode: SelectMode::Replace
        }]
    );
    let tree = a11y::tree(vcx);
    a11y::assert_a11y(
        &tree,
        "TreeItem",
        "Fillet 1, level 3",
        &State {
            selected: Some(true),
            ..State::default()
        },
    );
    a11y::assert_a11y(
        &tree,
        "TreeItem",
        "Extrude 1, level 3",
        &State {
            selected: Some(false),
            ..State::default()
        },
    );
    // Tab leaves the sidebar for the viewport; arrows there are not the tree's.
    vcx.simulate_keystrokes("tab down");
    vcx.run_until_parked();
    assert_eq!(a11y::tree(vcx).focus().as_deref(), Some("Region:Viewport"));
    assert_eq!(events(vcx).len(), 1);
}

/// The timeline toggle is a Tab stop, so it shows a ring when the keyboard reaches it.
#[test]
fn golden_timeline_toggle_focus() {
    let setup = Setup::AUTO;
    let bounds = RegionBounds::default();
    let init = |cx: &mut gpui::App, s: Scheme| {
        init(cx, s);
        force(cx, "timeline-toggle", VisualState::Focus);
    };
    golden::assert_golden(
        "shell",
        "timeline-toggle-focus-960x600",
        &spec_for((960.0, 600.0), setup),
        &init,
        &build(setup, &bounds),
    );
}
