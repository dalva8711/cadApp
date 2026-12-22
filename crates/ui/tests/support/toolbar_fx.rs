//! The title-band toolbar as the app composes it (sidebar toggle, Select and the modeling
//! tools, a divider and Export; the appearance control, palette and inspector toggle on the
//! trailing side), shared by the shell and toolbar tests so both show the full toolbar.
//! `cad-app`'s own test builds the real thing from the command registry.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cad_ui::segmented::{Segment, SegmentedControl};
use cad_ui::theme::Colors;
use cad_ui::tokens;
use cad_ui::toolbar::{self, ToolButton, ToolbarNav};
use cad_ui::widgets::Glyph;
use gpui::{IntoElement, ParentElement as _, Styled as _, Window, div, px};

/// `(id, glyph, label, shortcut, disabled reason)`.
pub type Item = (
    &'static str,
    Glyph,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
);
pub const LATER: Option<&str> = Some("Available in a later version");
pub const SIDEBAR: Item = (
    "sidebar",
    Glyph::SidebarToggle,
    "Toggle sidebar",
    Some("⌃⌘S"),
    None,
);
pub const TOOLS: &[Item] = &[
    ("sketch", Glyph::Sketch, "New sketch", None, LATER),
    ("extrude", Glyph::Extrude, "Extrude", None, LATER),
    ("revolve", Glyph::Revolve, "Revolve", None, LATER),
    ("fillet", Glyph::Fillet, "Fillet", None, LATER),
];
pub const EXPORT: Item = ("export", Glyph::Export, "Export as STL…", None, LATER);
pub const PALETTE: Item = (
    "palette",
    Glyph::CommandPalette,
    "Command palette",
    Some("⌘K"),
    None,
);
pub const INSPECTOR: Item = (
    "inspector",
    Glyph::InspectorToggle,
    "Toggle inspector",
    Some("⌥⌘I"),
    None,
);

/// Which buttons were activated (by id).
pub type Clicks = Rc<RefCell<Vec<&'static str>>>;

/// The shared state of one fixture toolbar.
#[derive(Clone)]
pub struct ToolbarFx {
    /// Roving focus; `leading` begins each frame on it.
    pub nav: ToolbarNav,
    /// Activated button ids.
    pub clicks: Clicks,
    /// Ids (`"select"`, `"palette"`, ...) a test has dimmed; `"theme"` dims all three segments.
    pub dimmed: Rc<RefCell<Vec<&'static str>>>,
    /// The selected appearance segment (Light at the start).
    pub theme: Rc<Cell<usize>>,
}

impl Default for ToolbarFx {
    fn default() -> Self {
        Self {
            nav: ToolbarNav::default(),
            clicks: Clicks::default(),
            dimmed: Rc::default(),
            theme: Rc::new(Cell::new(1)),
        }
    }
}

impl ToolbarFx {
    fn button(&self, c: &Colors, item: &Item) -> ToolButton {
        let (id, glyph, label, shortcut, reason) = *item;
        let clicks = Rc::clone(&self.clicks);
        let b = ToolButton::new(format!("tool-{id}"), glyph, label, *c)
            .nav(&self.nav)
            .shortcut(shortcut.map(Into::into))
            .on_click(move |_, _| clicks.borrow_mut().push(id));
        let reason = reason.or_else(|| self.dimmed.borrow().contains(&id).then_some("Dimmed"));
        match reason {
            Some(r) => b.disabled(Some(r.into())),
            None => b,
        }
    }

    /// The leading side. Call before [`ToolbarFx::trailing`] in a frame.
    pub fn leading(&self, c: &Colors, window: &Window, sidebar_open: bool) -> impl IntoElement {
        self.nav.begin(window);
        let clicks = Rc::clone(&self.clicks);
        let mut select = ToolButton::new("tool-select", Glyph::Select, "Select", *c)
            .nav(&self.nav)
            .selected(true)
            .on_click(move |_, _| clicks.borrow_mut().push("select"));
        if self.dimmed.borrow().contains(&"select") {
            select = select.disabled(Some("Dimmed".into()));
        }
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_6))
            .child(
                toolbar::group("group-panels", "Sidebar")
                    .child(self.button(c, &SIDEBAR).selected(sidebar_open)),
            )
            .child(toolbar::divider(c, window))
            .child(
                toolbar::group("group-tools", "Modeling tools")
                    .child(select)
                    .children(TOOLS.iter().map(|i| self.button(c, i))),
            )
            .child(toolbar::divider(c, window))
            .child(toolbar::group("group-export", "Export").child(self.button(c, &EXPORT)))
    }

    /// The trailing side.
    pub fn trailing(&self, c: &Colors, inspector_open: bool) -> impl IntoElement {
        let segments = SegmentedControl::new(
            "theme",
            "Appearance",
            vec![
                Segment::icon(Glyph::System, "System"),
                Segment::icon(Glyph::Light, "Light"),
                Segment::icon(Glyph::Dark, "Dark"),
            ],
            self.theme.get(),
            *c,
        )
        .nav(&self.nav)
        .disabled(self.dimmed.borrow().contains(&"theme"))
        .on_change({
            let theme = Rc::clone(&self.theme);
            let clicks = Rc::clone(&self.clicks);
            move |i, window, _| {
                theme.set(i);
                clicks.borrow_mut().push(["system", "light", "dark"][i % 3]);
                window.refresh();
            }
        });
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_8))
            .child(segments)
            .child(
                toolbar::group("group-view", "View")
                    .child(self.button(c, &PALETTE))
                    .child(self.button(c, &INSPECTOR).selected(inspector_open)),
            )
    }
}
