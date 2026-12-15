//! The window shell (design-system.md sections 10.1, 11 and 13; task 2.18): the title band, the
//! sidebar, viewport, inspector and timeline regions, their collapse rules, resize handles,
//! focus order and landmarks.
//!
//! Following ADR 0007 the shell is a component: `cad-app` hands it plain values (the document
//! title, the panel intents and widths, focus handles) and the content of each region, and gets
//! [`ShellEvent`]s back. It never reads application state. The region *contents* it can draw
//! itself ([`sidebar_content`], [`inspector_content`], [`timeline_content`]) render the view
//! models from [`crate::model`]; the real tree, inspector and timeline components (tasks 2.23 to
//! 2.27) replace them behind the same slots.
//!
//! The layout arithmetic is pure ([`Layout::compute`]) so the collapse rules and the
//! no-overlap guarantee are unit-tested without a window.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, FocusHandle, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Render, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, prelude::FluentBuilder as _,
    px, size,
};

use crate::debug_states::{VisualState, forced};
use crate::model::{
    InspectorModel, ItemIcon, PropValue, RowState, TimelineModel, TreeModel, TreeRow,
};
use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;
use crate::widgets::{self, Glyph};

/// Below this window width the inspector collapses first (section 11).
pub const INSPECTOR_COLLAPSE_BELOW_WIDTH: f32 = 1100.0;
/// Below this window width the sidebar collapses to hidden (section 11).
pub const SIDEBAR_COLLAPSE_BELOW_WIDTH: f32 = 1000.0;
/// Below this window height the timeline starts collapsed (section 11).
pub const TIMELINE_COLLAPSE_BELOW_HEIGHT: f32 = 700.0;
/// The viewport never gets narrower than this while a panel is open (section 11).
pub const VIEWPORT_MIN_WIDTH: f32 = 480.0;
/// Width of a resize handle's hit area (section 11).
pub const RESIZE_HIT_WIDTH: f32 = 8.0;

/// One of the three collapsible panels.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Panel {
    /// The left sidebar.
    Sidebar,
    /// The right inspector.
    Inspector,
    /// The bottom timeline.
    Timeline,
}

/// A focusable region of the window, in focus order (section 11).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Region {
    /// The title and tool band.
    Toolbar,
    /// The history and bodies sidebar.
    Sidebar,
    /// The 3D viewport.
    Viewport,
    /// The properties inspector.
    Inspector,
    /// The bottom timeline.
    Timeline,
}

impl Region {
    /// Every region in focus order: toolbar, sidebar, viewport, inspector, timeline.
    pub const ORDER: [Self; 5] = [
        Self::Toolbar,
        Self::Sidebar,
        Self::Viewport,
        Self::Inspector,
        Self::Timeline,
    ];

    /// The landmark name `VoiceOver` reads (section 11).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Toolbar => "Toolbar",
            Self::Sidebar => "Sidebar",
            Self::Viewport => "Viewport",
            Self::Inspector => "Inspector",
            Self::Timeline => "Timeline",
        }
    }

    /// The panel behind this region, if it can be collapsed.
    #[must_use]
    pub const fn panel(self) -> Option<Panel> {
        match self {
            Self::Sidebar => Some(Panel::Sidebar),
            Self::Inspector => Some(Panel::Inspector),
            Self::Timeline => Some(Panel::Timeline),
            Self::Toolbar | Self::Viewport => None,
        }
    }
}

/// The next region F6 (`forward`) or Shift-F6 moves to, skipping regions that aren't `visible`.
/// With no current region (focus is elsewhere) it starts at the first visible one, or the last
/// when going backward. `None` if no region is visible.
#[must_use]
pub fn cycle_region(
    current: Option<Region>,
    forward: bool,
    visible: impl Fn(Region) -> bool,
) -> Option<Region> {
    let order = Region::ORDER;
    let n = order.len();
    let start = current.and_then(|c| order.iter().position(|r| *r == c));
    (1..=n)
        .map(|step| match (start, forward) {
            (Some(i), true) => (i + step) % n,
            (Some(i), false) => (i + n - step % n) % n,
            (None, true) => step - 1,
            (None, false) => n - step,
        })
        .filter_map(|i| order.get(i).copied())
        .find(|r| visible(*r))
}

/// Whether a panel is wanted open, closed, or left to the window-size rules.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PanelIntent {
    /// Follow the collapse rules: open when the window is large enough.
    #[default]
    Auto,
    /// The user opened it; it stays open at any window size.
    Open,
    /// The user closed it; it stays closed.
    Closed,
}

impl PanelIntent {
    /// Whether the panel is open, given whether the window size alone would open it.
    #[must_use]
    pub const fn resolve(self, auto_open: bool) -> bool {
        match self {
            Self::Auto => auto_open,
            Self::Open => true,
            Self::Closed => false,
        }
    }

    /// The intent after the user toggles a panel that is currently `open`.
    #[must_use]
    pub const fn toggled(open: bool) -> Self {
        if open { Self::Closed } else { Self::Open }
    }
}

/// What [`Layout::compute`] needs: the window size and what the user asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LayoutRequest {
    /// Window content size in points.
    pub window: (f32, f32),
    /// Sidebar intent.
    pub sidebar: PanelIntent,
    /// Inspector intent.
    pub inspector: PanelIntent,
    /// Timeline intent.
    pub timeline: PanelIntent,
    /// Wanted sidebar width.
    pub sidebar_width: f32,
    /// Wanted inspector width.
    pub inspector_width: f32,
}

/// The resolved geometry of the shell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    /// Window content size in points.
    pub window: (f32, f32),
    /// Sidebar width, or `None` when it is hidden.
    pub sidebar: Option<f32>,
    /// Inspector width, or `None` when it is hidden.
    pub inspector: Option<f32>,
    /// Whether the timeline is the 28 pt strip.
    pub timeline_collapsed: bool,
}

impl Layout {
    /// Applies the collapse rules and keeps the viewport at least [`VIEWPORT_MIN_WIDTH`] wide:
    /// first the inspector shrinks toward its minimum, then the sidebar, and only then is the
    /// inspector (and last the sidebar) hidden. Widths are clamped to their allowed ranges and a
    /// non-finite width falls back to the default.
    #[must_use]
    pub fn compute(req: LayoutRequest) -> Self {
        let (w, h) = req.window;
        let clamp = |v: f32, min: f32, max: f32, default: f32| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                default
            }
        };
        let mut sidebar = req
            .sidebar
            .resolve(w >= SIDEBAR_COLLAPSE_BELOW_WIDTH)
            .then(|| {
                clamp(
                    req.sidebar_width,
                    tokens::SIDEBAR_WIDTH_MIN,
                    tokens::SIDEBAR_WIDTH_MAX,
                    tokens::SIDEBAR_WIDTH,
                )
            });
        let mut inspector = req
            .inspector
            .resolve(w >= INSPECTOR_COLLAPSE_BELOW_WIDTH)
            .then(|| {
                clamp(
                    req.inspector_width,
                    tokens::INSPECTOR_WIDTH_MIN,
                    tokens::INSPECTOR_WIDTH_MAX,
                    tokens::INSPECTOR_WIDTH,
                )
            });
        let used = |s: Option<f32>, i: Option<f32>| s.unwrap_or(0.0) + i.unwrap_or(0.0);
        // Shrink the inspector, then the sidebar, toward their minimums.
        // (A no-op when there is room: the width is only ever lowered to what is left.)
        if let Some(i) = inspector.as_mut() {
            let room =
                (w - VIEWPORT_MIN_WIDTH - sidebar.unwrap_or(0.0)).max(tokens::INSPECTOR_WIDTH_MIN);
            *i = i.min(room);
        }
        if let Some(s) = sidebar.as_mut() {
            let room =
                (w - VIEWPORT_MIN_WIDTH - inspector.unwrap_or(0.0)).max(tokens::SIDEBAR_WIDTH_MIN);
            *s = s.min(room);
        }
        // Still too narrow (below the supported minimum window): hide, inspector first.
        if w - used(sidebar, inspector) < VIEWPORT_MIN_WIDTH {
            inspector = None;
        }
        if w - used(sidebar, inspector) < VIEWPORT_MIN_WIDTH {
            sidebar = None;
        }
        Self {
            window: req.window,
            sidebar,
            inspector,
            timeline_collapsed: !req.timeline.resolve(h >= TIMELINE_COLLAPSE_BELOW_HEIGHT),
        }
    }

    /// Height of the timeline region.
    #[must_use]
    pub fn timeline_height(&self) -> f32 {
        if self.timeline_collapsed {
            tokens::TIMELINE_HEIGHT_COLLAPSED
        } else {
            tokens::TIMELINE_HEIGHT
        }
    }

    /// Whether `region` is on screen. The toolbar, viewport and (collapsed) timeline always are.
    #[must_use]
    pub fn is_visible(&self, region: Region) -> bool {
        match region {
            Region::Sidebar => self.sidebar.is_some(),
            Region::Inspector => self.inspector.is_some(),
            Region::Toolbar | Region::Viewport | Region::Timeline => true,
        }
    }

    /// The viewport rectangle `(x, y, width, height)` in window points.
    #[must_use]
    pub fn viewport_rect(&self) -> (f32, f32, f32, f32) {
        let x = self.sidebar.unwrap_or(0.0);
        let y = tokens::TOOLBAR_HEIGHT;
        let w = self.window.0 - x - self.inspector.unwrap_or(0.0);
        let h = self.window.1 - y - self.timeline_height();
        (x, y, w.max(0.0), h.max(0.0))
    }

    /// Whether `panel` is open (for the timeline: expanded rather than the strip).
    #[must_use]
    pub fn is_open(&self, panel: Panel) -> bool {
        match panel {
            Panel::Sidebar => self.sidebar.is_some(),
            Panel::Inspector => self.inspector.is_some(),
            Panel::Timeline => !self.timeline_collapsed,
        }
    }
}

/// What the shell reports to `cad-app`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ShellEvent {
    /// A resize handle is being dragged: the panel's new wanted width (not yet clamped).
    Resize {
        /// The panel.
        panel: Panel,
        /// Wanted width in points.
        width: f32,
    },
    /// A resize handle was double-clicked: go back to the default width.
    ResetWidth(Panel),
    /// The timeline header was clicked or activated from the keyboard.
    Toggle(Panel),
}

/// Handler for [`ShellEvent`]s.
pub type ShellHandler = Rc<dyn Fn(ShellEvent, &mut Window, &mut App)>;

/// Where each region was last painted, shared with the code that wants to read it (the layout
/// test, SELFTEST).
#[derive(Clone, Default)]
pub struct RegionBounds(Rc<RefCell<HashMap<Region, Bounds<Pixels>>>>);

impl RegionBounds {
    /// The last painted bounds of `region`, if it has been painted (a hidden panel hasn't).
    #[must_use]
    pub fn get(&self, region: Region) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(&region).copied()
    }

    /// Every painted region with its bounds.
    #[must_use]
    pub fn all(&self) -> Vec<(Region, Bounds<Pixels>)> {
        self.0.borrow().iter().map(|(r, b)| (*r, *b)).collect()
    }

    /// Forgets everything (called at the start of each shell render).
    fn reset(&self) {
        self.0.borrow_mut().clear();
    }

    fn record(&self, region: Region, bounds: Bounds<Pixels>) {
        self.0.borrow_mut().insert(region, bounds);
    }

    /// A zero-size element that records its parent's bounds under `region` when painted.
    fn probe(&self, region: Region) -> impl IntoElement {
        let this = self.clone();
        canvas(move |b, _, _| this.record(region, b), |_, (), _, _| {})
            .absolute()
            .size_full()
    }
}

/// The focus handles the shell attaches to its regions. The viewport's handle belongs to the
/// viewport itself (it hosts the native view).
#[derive(Clone)]
pub struct ShellFocus {
    /// The title and tool band (focusing it then pressing Tab reaches the first tool).
    pub toolbar: FocusHandle,
    /// The sidebar region.
    pub sidebar: FocusHandle,
    /// The inspector region.
    pub inspector: FocusHandle,
    /// The timeline region.
    pub timeline: FocusHandle,
    /// The timeline's header button (inside the timeline region).
    pub timeline_header: FocusHandle,
}

impl ShellFocus {
    /// The handle of a region the shell owns (`None` for the viewport).
    #[must_use]
    pub fn handle(&self, region: Region) -> Option<&FocusHandle> {
        match region {
            Region::Toolbar => Some(&self.toolbar),
            Region::Sidebar => Some(&self.sidebar),
            Region::Inspector => Some(&self.inspector),
            Region::Timeline => Some(&self.timeline),
            Region::Viewport => None,
        }
    }
}

/// The tab-index group of each region, so Tab goes toolbar, sidebar, viewport, inspector,
/// timeline although the timeline sits before the inspector in the element tree. The toolbar's
/// own controls keep index 0, so they come first.
#[must_use]
pub const fn tab_index(region: Region) -> isize {
    match region {
        Region::Toolbar => 0,
        Region::Sidebar => 1,
        Region::Viewport => 2,
        Region::Inspector => 3,
        Region::Timeline => 4,
    }
}

/// The focus handle to track on the viewport host: a Tab stop at the viewport's place in the
/// focus order. (Regions inside the shell get theirs from the shell.)
#[must_use]
pub fn viewport_focus(handle: &FocusHandle) -> FocusHandle {
    handle
        .clone()
        .tab_stop(true)
        .tab_index(tab_index(Region::Viewport))
}

/// The keyboard focus ring (section 9), drawn inside the element it is a child of. Shown only
/// when focus arrived from the keyboard, so a mouse click on a region stays quiet.
#[must_use]
pub fn focus_ring(colors: &Colors) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .border(px(tokens::FOCUS_RING_WIDTH))
        .border_color(colors.border_focus)
}

/// Whether the focus ring of `region` should show now (honours the forced-state override).
#[must_use]
pub fn ring_visible(handle: &FocusHandle, id: &str, window: &Window, cx: &App) -> bool {
    match forced(cx, id) {
        Some(state) => state == VisualState::Focus,
        None => handle.is_focused(window) && window.last_input_was_keyboard(),
    }
}

/// The drag payload of a resize handle.
#[derive(Clone, Copy)]
struct ResizeDrag(Panel);

/// The empty view GPUI shows while dragging (the handle itself gives the feedback).
struct NoDragPreview;

impl Render for NoDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The window shell. Build it in `render` and return it as the root element.
#[derive(IntoElement)]
pub struct Shell {
    colors: Colors,
    title: SharedString,
    layout: Layout,
    focus: ShellFocus,
    bounds: RegionBounds,
    on_event: ShellHandler,
    toolbar: AnyElement,
    toolbar_trailing: AnyElement,
    viewport: AnyElement,
    sidebar: AnyElement,
    inspector: AnyElement,
    timeline: AnyElement,
}

impl Shell {
    /// A shell for `layout`, with every slot empty. `colors` must already have the material
    /// resolved (`theme::colors(dark, material)`).
    #[must_use]
    pub fn new(
        colors: Colors,
        title: impl Into<SharedString>,
        layout: Layout,
        focus: ShellFocus,
        bounds: RegionBounds,
        on_event: ShellHandler,
    ) -> Self {
        Self {
            colors,
            title: title.into(),
            layout,
            focus,
            bounds,
            on_event,
            toolbar: div().into_any_element(),
            toolbar_trailing: div().into_any_element(),
            viewport: div().into_any_element(),
            sidebar: div().into_any_element(),
            inspector: div().into_any_element(),
            timeline: div().into_any_element(),
        }
    }

    /// The tool controls shown after the title.
    #[must_use]
    pub fn toolbar(mut self, el: impl IntoElement) -> Self {
        self.toolbar = el.into_any_element();
        self
    }

    /// The controls at the trailing edge of the title band. The empty band between them and
    /// [`Shell::toolbar`] still drags the window.
    #[must_use]
    pub fn toolbar_trailing(mut self, el: impl IntoElement) -> Self {
        self.toolbar_trailing = el.into_any_element();
        self
    }

    /// The viewport host.
    #[must_use]
    pub fn viewport(mut self, el: impl IntoElement) -> Self {
        self.viewport = el.into_any_element();
        self
    }

    /// The sidebar content.
    #[must_use]
    pub fn sidebar(mut self, el: impl IntoElement) -> Self {
        self.sidebar = el.into_any_element();
        self
    }

    /// The inspector content.
    #[must_use]
    pub fn inspector(mut self, el: impl IntoElement) -> Self {
        self.inspector = el.into_any_element();
        self
    }

    /// The timeline content (below the always-present header).
    #[must_use]
    pub fn timeline(mut self, el: impl IntoElement) -> Self {
        self.timeline = el.into_any_element();
        self
    }
}

impl RenderOnce for Shell {
    #[allow(clippy::too_many_lines)]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.bounds.reset();
        let Self {
            colors,
            title,
            layout,
            focus,
            bounds,
            on_event,
            toolbar,
            toolbar_trailing,
            viewport,
            sidebar,
            inspector,
            timeline,
        } = self;
        let hairline = px(1.0 / window.scale_factor().max(1.0));

        // In native full screen the traffic lights are gone, so their space is not reserved.
        let title_lead = if window.is_fullscreen() {
            tokens::SPACE_4
        } else {
            tokens::TRAFFIC_LIGHTS_WIDTH + tokens::SPACE_4
        };

        // The title band: native traffic lights, `space.4`, the document name, then the tools.
        let band = div()
            .id("title-band")
            .role(Role::Toolbar)
            .aria_label(Region::Toolbar.label())
            .track_focus(&focus.toolbar)
            .tab_group()
            .tab_index(tab_index(Region::Toolbar))
            .relative()
            .h(px(tokens::TOOLBAR_HEIGHT))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .bg(colors.surface_toolbar)
            .border_b(hairline)
            .border_color(colors.border_hairline)
            .on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            .child(bounds.probe(Region::Toolbar))
            .child(div().flex_none().w(px(title_lead)))
            .child(
                div()
                    .id("document-title")
                    .role(Role::Label)
                    .aria_label(title.clone())
                    .flex_none()
                    .max_w(px(tokens::TITLE_MAX_WIDTH))
                    .truncate()
                    .type_step(tokens::TYPE_BODY_EMPHASIS)
                    .text_color(colors.text_primary)
                    .child(title),
            )
            .child(
                // A press on a tool must not start a window move (the band does that).
                div()
                    .id("toolbar-controls")
                    .flex_none()
                    .ml(px(tokens::SPACE_6))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(toolbar),
            )
            .child(div().flex_1().min_w_0())
            .child(
                div()
                    .id("toolbar-controls-trailing")
                    .flex_none()
                    .mr(px(tokens::SPACE_4))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(toolbar_trailing),
            )
            .when(
                ring_visible(&focus.toolbar, "region-toolbar", window, cx),
                |d| d.child(focus_ring(&colors)),
            );

        // Resize handles: 1 pt hairlines (the panel borders) with an 8 pt hit area.
        let handle = |panel: Panel, id: &'static str, left: Option<f32>, right: Option<f32>| {
            let on_event = Rc::clone(&on_event);
            let mut h = div()
                .id(id)
                .absolute()
                .top_0()
                .h_full()
                .w(px(RESIZE_HIT_WIDTH))
                .cursor_col_resize()
                .on_drag(ResizeDrag(panel), |_, _, _, cx| cx.new(|_| NoDragPreview))
                .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                    if e.click_count == 2 {
                        on_event(ShellEvent::ResetWidth(panel), window, cx);
                        cx.stop_propagation();
                    }
                });
            if let Some(l) = left {
                h = h.left(px(l - RESIZE_HIT_WIDTH / 2.0));
            }
            if let Some(r) = right {
                h = h.right(px(r - RESIZE_HIT_WIDTH / 2.0));
            }
            h
        };

        let region = |region: Region, id: &'static str, focus: &FocusHandle, body: AnyElement| {
            let ring = ring_visible(focus, id, window, cx);
            // The container is its own tab group, and GPUI registers its focus handle first
            // inside that group: Tab reaches the region, then whatever focusable it holds.
            div()
                .id(id)
                .role(Role::Region)
                .aria_label(region.label())
                .track_focus(&focus.clone().tab_stop(true))
                .tab_group()
                .tab_index(tab_index(region))
                .relative()
                .flex()
                .flex_col()
                .child(bounds.probe(region))
                .child(body)
                .when(ring, |d| d.child(focus_ring(&colors)))
        };

        let sidebar_el = layout.sidebar.map(|w| {
            region(Region::Sidebar, "region-sidebar", &focus.sidebar, sidebar)
                .flex_none()
                .w(px(w))
                .h_full()
                .bg(colors.surface_sidebar)
                .border_r(hairline)
                .border_color(colors.border_hairline)
        });
        let inspector_el = layout.inspector.map(|w| {
            region(
                Region::Inspector,
                "region-inspector",
                &focus.inspector,
                inspector,
            )
            .flex_none()
            .w(px(w))
            .h_full()
            .bg(colors.surface_inspector)
            .border_l(hairline)
            .border_color(colors.border_hairline)
        });

        // The timeline: a header strip that is always there, and the body when expanded.
        let collapsed = layout.timeline_collapsed;
        let toggle_event = Rc::clone(&on_event);
        let header = div()
            .id("timeline-toggle")
            .role(Role::Button)
            .aria_label(if collapsed {
                "Show timeline"
            } else {
                "Hide timeline"
            })
            .track_focus(&focus.timeline_header.clone().tab_stop(true))
            .flex_none()
            .h(px(tokens::TIMELINE_HEIGHT_COLLAPSED))
            .w_full()
            .px(px(tokens::SPACE_3))
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_1))
            .cursor_pointer()
            .type_step(tokens::TYPE_CAPTION)
            .text_color(colors.text_secondary)
            .hover(|s| s.bg(colors.control_hover))
            .on_click(move |_, window, cx| {
                toggle_event(ShellEvent::Toggle(Panel::Timeline), window, cx);
            })
            .child(widgets::glyph(
                if collapsed {
                    Glyph::ChevronRight
                } else {
                    Glyph::ChevronDown
                },
                tokens::ICON_SIZE,
            ))
            .child("Timeline");
        let timeline_el = region(
            Region::Timeline,
            "region-timeline",
            &focus.timeline,
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(header)
                .when(!collapsed, |d| {
                    d.child(div().flex_1().min_h_0().child(timeline))
                })
                .into_any_element(),
        )
        .flex_none()
        .w_full()
        .h(px(layout.timeline_height()))
        .bg(colors.surface_inspector)
        .border_t(hairline)
        .border_color(colors.border_hairline);

        let viewport_el = div()
            .id("region-viewport")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(colors.surface_viewport)
            .child(bounds.probe(Region::Viewport))
            .child(viewport);

        let drag_event = Rc::clone(&on_event);
        let row = div()
            .id("shell-row")
            .relative()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .w_full()
            .on_drag_move::<ResizeDrag>(move |e, window, cx| {
                let ResizeDrag(panel) = *e.drag(cx);
                let x = f32::from(e.event.position.x);
                let width = match panel {
                    Panel::Sidebar => x - f32::from(e.bounds.left()),
                    Panel::Inspector => f32::from(e.bounds.right()) - x,
                    Panel::Timeline => return,
                };
                drag_event(ShellEvent::Resize { panel, width }, window, cx);
            })
            .children(sidebar_el)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(viewport_el)
                    .child(timeline_el),
            )
            .children(inspector_el)
            .children(
                layout
                    .sidebar
                    .map(|w| handle(Panel::Sidebar, "resize-sidebar", Some(w), None)),
            )
            .children(
                layout
                    .inspector
                    .map(|w| handle(Panel::Inspector, "resize-inspector", None, Some(w))),
            );

        div()
            .id("shell")
            .size_full()
            .flex()
            .flex_col()
            .child(band)
            .child(row)
    }
}

// ---------------------------------------------------------------------------------------------
// Placeholder region content, drawn from the view models (replaced by tasks 2.23 to 2.27).

/// An empty-state panel (section 10.14): icon, `title2` title and one line of help.
fn empty_state(colors: &Colors, glyph: Glyph, title: &str, help: &str) -> gpui::Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(tokens::SPACE_8))
        .px(px(tokens::SPACE_4))
        .child(
            div()
                .text_color(colors.text_tertiary)
                .child(widgets::glyph(glyph, tokens::ICON_SIZE_EMPTY_STATE)),
        )
        .child(
            div()
                .type_step(tokens::TYPE_TITLE2)
                .text_color(colors.text_primary)
                .text_center()
                .child(SharedString::from(title.to_owned())),
        )
        .child(
            div()
                .type_step(tokens::TYPE_BODY)
                .text_color(colors.text_secondary)
                .text_center()
                .child(SharedString::from(help.to_owned())),
        )
}

fn glyph_for(icon: ItemIcon) -> Glyph {
    match icon {
        ItemIcon::Folder => Glyph::Folder,
        ItemIcon::Body => Glyph::Body,
        ItemIcon::Sketch => Glyph::Sketch,
        ItemIcon::Extrude => Glyph::Extrude,
        ItemIcon::Plane
        | ItemIcon::Origin
        | ItemIcon::Revolve
        | ItemIcon::Fillet
        | ItemIcon::Chamfer
        | ItemIcon::Hole
        | ItemIcon::Boolean => Glyph::Layers,
    }
}

/// The sidebar region body for a tree model: a section header and the visible rows, or the
/// empty state when the model has none.
#[must_use]
pub fn sidebar_content(colors: &Colors, tree: &TreeModel) -> AnyElement {
    if tree.is_empty() {
        return empty_state(
            colors,
            Glyph::Body,
            "Nothing here yet",
            "Sketch a shape to get started.",
        )
        .into_any_element();
    }
    let rows = tree.visible_rows().map(|row| tree_row(colors, row));
    div()
        .id("sidebar-list")
        .role(Role::List)
        .aria_label("Parts and features")
        .size_full()
        .flex()
        .flex_col()
        .p(px(tokens::SPACE_2))
        .child(
            div()
                .h(px(tokens::SIZE_CONTROL_REGULAR))
                .px(px(tokens::SPACE_2))
                .flex()
                .items_center()
                .type_step(tokens::TYPE_BODY_EMPHASIS)
                .text_color(colors.text_secondary)
                .child("History"),
        )
        .children(rows)
        .into_any_element()
}

fn tree_row(colors: &Colors, row: &TreeRow) -> impl IntoElement {
    let (text, glyph_color) = match &row.state {
        RowState::Suppressed => (colors.text_tertiary, colors.text_tertiary),
        RowState::Error(_) => (colors.text_primary, colors.status_danger),
        RowState::Ok | RowState::AiMade => (colors.text_primary, colors.text_secondary),
    };
    div()
        .id(SharedString::from(format!("row-{}", row.key)))
        .role(Role::ListItem)
        .aria_label(SharedString::from(row.accessibility_label()))
        .h(px(tokens::SIZE_CONTROL_REGULAR))
        .pl(px(tokens::SPACE_2 + f32::from(row.depth) * tokens::SPACE_4))
        .pr(px(tokens::SPACE_2))
        .flex()
        .items_center()
        .gap(px(tokens::SPACE_2))
        .rounded(px(tokens::RADIUS_CONTROL))
        .when(row.selected, |d| {
            d.bg(colors.accent_subtle)
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .text_color(text)
        .type_step(tokens::TYPE_BODY)
        .child(
            div()
                .flex_none()
                .text_color(glyph_color)
                .child(widgets::glyph(glyph_for(row.icon), tokens::ICON_SIZE)),
        )
        .child(
            div()
                .truncate()
                .child(SharedString::from(row.label.clone())),
        )
}

fn format_value(value: &PropValue) -> String {
    match value {
        PropValue::Length(mm) => format!("{mm} mm"),
        PropValue::Angle(deg) => format!("{deg}°"),
        PropValue::Bool(on) => if *on { "On" } else { "Off" }.to_owned(),
        PropValue::Choice { .. } => value.choice_label().unwrap_or_default().to_owned(),
        PropValue::Text(t) => t.clone(),
    }
}

/// The inspector region body for an inspector model: sections of label and value rows, or the
/// empty state when nothing is selected.
#[must_use]
pub fn inspector_content(colors: &Colors, model: &InspectorModel) -> AnyElement {
    if model.is_empty() {
        return empty_state(
            colors,
            Glyph::Select,
            "No selection",
            "Select a shape or a feature to see its settings.",
        )
        .into_any_element();
    }
    div()
        .id("inspector-list")
        .role(Role::List)
        .aria_label("Properties")
        .size_full()
        .flex()
        .flex_col()
        .gap(px(tokens::SPACE_4))
        .p(px(tokens::SPACE_4))
        .children(model.sections.iter().map(|section| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(tokens::SIZE_CONTROL_REGULAR))
                        .flex()
                        .items_center()
                        .type_step(tokens::TYPE_BODY_EMPHASIS)
                        .text_color(colors.text_secondary)
                        .child(SharedString::from(section.title.clone())),
                )
                .children(section.rows.iter().map(|row| {
                    let value = format_value(&row.value);
                    div()
                        .id(SharedString::from(format!("prop-{}", row.key)))
                        .role(Role::ListItem)
                        .aria_label(SharedString::from(format!("{}, {value}", row.label)))
                        .h(px(tokens::SIZE_CONTROL_REGULAR))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(tokens::SPACE_2))
                        .type_step(tokens::TYPE_BODY)
                        .child(
                            div()
                                .text_color(colors.text_secondary)
                                .child(SharedString::from(row.label.clone())),
                        )
                        .child(
                            div()
                                .text_color(if row.read_only {
                                    colors.text_tertiary
                                } else {
                                    colors.text_primary
                                })
                                .child(SharedString::from(value)),
                        )
                }))
        }))
        .into_any_element()
}

/// The timeline body (below the shell's header): the steps as chips with the rollback cursor,
/// or a muted line when there are none.
#[must_use]
pub fn timeline_content(colors: &Colors, model: &TimelineModel) -> AnyElement {
    if model.steps.is_empty() {
        return div()
            .size_full()
            .px(px(tokens::SPACE_3))
            .type_step(tokens::TYPE_FOOTNOTE)
            .text_color(colors.text_tertiary)
            .child("Features you add appear here.")
            .into_any_element();
    }
    let cursor = model.clamped_cursor();
    div()
        .id("timeline-steps")
        .role(Role::List)
        .aria_label("Features")
        .size_full()
        .px(px(tokens::SPACE_3))
        .flex()
        .flex_row()
        .items_start()
        .gap(px(tokens::SPACE_1))
        .overflow_hidden()
        .children(model.steps.iter().enumerate().flat_map(|(i, step)| {
            let rolled_back = model.is_rolled_back(i);
            let color = if rolled_back {
                colors.text_disabled
            } else if step.state.is_error() {
                colors.status_danger
            } else {
                colors.text_primary
            };
            let bar = (i == cursor && i > 0).then(|| {
                div()
                    .flex_none()
                    .w(px(tokens::FOCUS_RING_WIDTH))
                    .h(px(tokens::SIZE_CONTROL_SMALL))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(colors.accent_default)
                    .into_any_element()
            });
            let chip = div()
                .id(SharedString::from(format!("step-{}", step.key)))
                .role(Role::ListItem)
                .aria_label(SharedString::from(step.label.clone()))
                .flex_none()
                .h(px(tokens::SIZE_CONTROL_SMALL))
                .px(px(tokens::SPACE_2))
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_1))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(colors.control_fill)
                .text_color(color)
                .type_step(tokens::TYPE_FOOTNOTE)
                .child(widgets::glyph(glyph_for(step.icon), tokens::ICON_SIZE))
                .child(SharedString::from(step.label.clone()))
                .into_any_element();
            bar.into_iter().chain(std::iter::once(chip))
        }))
        .into_any_element()
}

/// The viewport rectangle of `layout` as gpui bounds, for masking in goldens.
#[must_use]
pub fn viewport_bounds(layout: &Layout) -> Bounds<Pixels> {
    let (x, y, w, h) = layout.viewport_rect();
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(w: f32, h: f32) -> LayoutRequest {
        LayoutRequest {
            window: (w, h),
            sidebar: PanelIntent::Auto,
            inspector: PanelIntent::Auto,
            timeline: PanelIntent::Auto,
            sidebar_width: tokens::SIDEBAR_WIDTH,
            inspector_width: tokens::INSPECTOR_WIDTH,
        }
    }

    #[test]
    fn wide_window_shows_everything_at_default_widths() {
        let l = Layout::compute(req(1440.0, 900.0));
        assert_eq!(l.sidebar, Some(240.0));
        assert_eq!(l.inspector, Some(280.0));
        assert!(!l.timeline_collapsed);
        assert_eq!(l.viewport_rect(), (240.0, 52.0, 920.0, 900.0 - 52.0 - 96.0));
    }

    #[test]
    fn inspector_collapses_first_then_sidebar() {
        let l = Layout::compute(req(1099.0, 900.0));
        assert_eq!((l.sidebar.is_some(), l.inspector.is_some()), (true, false));
        let l = Layout::compute(req(1100.0, 900.0));
        assert!(l.inspector.is_some());
        let l = Layout::compute(req(999.0, 900.0));
        assert_eq!((l.sidebar.is_some(), l.inspector.is_some()), (false, false));
        let l = Layout::compute(req(960.0, 600.0));
        assert_eq!((l.sidebar, l.inspector), (None, None));
        assert!(
            l.timeline_collapsed,
            "under 700 pt tall the timeline is the strip"
        );
    }

    #[test]
    fn user_intent_overrides_the_collapse_rules() {
        let mut r = req(960.0, 600.0);
        r.sidebar = PanelIntent::Open;
        r.inspector = PanelIntent::Open;
        r.timeline = PanelIntent::Open;
        // Both panels shrink to their minimums so the viewport keeps 480 pt.
        r.sidebar_width = 360.0;
        r.inspector_width = 400.0;
        let l = Layout::compute(r);
        assert_eq!((l.sidebar, l.inspector), (Some(240.0), Some(240.0)));
        assert!(!l.timeline_collapsed);
        let (_, _, w, _) = l.viewport_rect();
        assert!(w >= VIEWPORT_MIN_WIDTH - 0.01, "viewport {w}");
        r.sidebar_width = 240.0;
        r.inspector_width = 280.0;
        let l = Layout::compute(r);
        assert_eq!((l.sidebar, l.inspector), (Some(240.0), Some(240.0)));
        // A closed panel stays closed in a big window.
        let mut r = req(1440.0, 900.0);
        r.sidebar = PanelIntent::Closed;
        assert_eq!(Layout::compute(r).sidebar, None);
    }

    #[test]
    fn widths_are_clamped_and_never_non_finite() {
        let mut r = req(1600.0, 900.0);
        r.sidebar_width = 10.0;
        r.inspector_width = 10_000.0;
        let l = Layout::compute(r);
        assert_eq!((l.sidebar, l.inspector), (Some(200.0), Some(400.0)));
        r.sidebar_width = f32::NAN;
        r.inspector_width = f32::INFINITY;
        let l = Layout::compute(r);
        assert_eq!((l.sidebar, l.inspector), (Some(240.0), Some(280.0)));
    }

    #[test]
    fn viewport_is_never_narrower_than_the_minimum() {
        for w in (960..=1700).step_by(7) {
            for sidebar in [PanelIntent::Auto, PanelIntent::Open, PanelIntent::Closed] {
                for inspector in [PanelIntent::Auto, PanelIntent::Open, PanelIntent::Closed] {
                    #[allow(clippy::cast_precision_loss)]
                    let mut r = req(w as f32, 800.0);
                    r.sidebar = sidebar;
                    r.inspector = inspector;
                    r.sidebar_width = 360.0;
                    r.inspector_width = 400.0;
                    let (_, _, vw, _) = Layout::compute(r).viewport_rect();
                    assert!(
                        vw >= VIEWPORT_MIN_WIDTH - 0.01,
                        "w={w} {sidebar:?} {inspector:?}: {vw}"
                    );
                }
            }
        }
    }

    #[test]
    fn toggling_flips_the_effective_state() {
        assert_eq!(PanelIntent::toggled(true), PanelIntent::Closed);
        assert_eq!(PanelIntent::toggled(false), PanelIntent::Open);
        assert!(PanelIntent::Auto.resolve(true) && !PanelIntent::Auto.resolve(false));
    }

    #[test]
    fn f6_cycles_visible_regions_in_focus_order() {
        let all = |_| true;
        assert_eq!(
            cycle_region(Some(Region::Toolbar), true, all),
            Some(Region::Sidebar)
        );
        assert_eq!(
            cycle_region(Some(Region::Timeline), true, all),
            Some(Region::Toolbar)
        );
        assert_eq!(
            cycle_region(Some(Region::Toolbar), false, all),
            Some(Region::Timeline)
        );
        assert_eq!(cycle_region(None, true, all), Some(Region::Toolbar));
        assert_eq!(cycle_region(None, false, all), Some(Region::Timeline));
        let no_panels = |r| !matches!(r, Region::Sidebar | Region::Inspector);
        assert_eq!(
            cycle_region(Some(Region::Toolbar), true, no_panels),
            Some(Region::Viewport)
        );
        assert_eq!(
            cycle_region(Some(Region::Viewport), true, no_panels),
            Some(Region::Timeline)
        );
        assert_eq!(
            cycle_region(Some(Region::Viewport), false, no_panels),
            Some(Region::Toolbar)
        );
        assert_eq!(cycle_region(Some(Region::Viewport), true, |_| false), None);
    }
}
