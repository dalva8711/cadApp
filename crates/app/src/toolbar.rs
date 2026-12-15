//! The toolbar's two halves, built from the command registry (task 2.21, ADR 0008): every
//! command button takes its title, glyph, live shortcut and availability from the registry, and
//! the groups, their order and the divider come from `commands::surfaces`.
//!
//! The functions are free of `Workspace` (they take the facts they need and callbacks for the
//! two kinds of click), so a test builds exactly what the window shows.

use std::rc::Rc;

use cad_ui::segmented::{Segment, SegmentedControl};
use cad_ui::theme::Colors;
use cad_ui::tokens;
use cad_ui::toolbar::{self, ToolButton, ToolbarNav};
use cad_ui::widgets::{self, Glyph};
use gpui::{App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::app_state::ActiveTool;
use crate::commands::{self, Availability, CommandSpec, surfaces::ToolbarGroup};
use crate::workspace::ThemePref;

/// Called when a command button is activated.
pub type CommandHandler = Rc<dyn Fn(&'static CommandSpec, &mut Window, &mut App)>;
/// Called when an appearance segment is activated.
pub type ThemeHandler = Rc<dyn Fn(ThemePref, &mut Window, &mut App)>;

/// What the toolbar shows and where its clicks go.
pub struct ToolbarContext<'a> {
    /// Resolved colours.
    pub colors: &'a Colors,
    /// Roving focus shared by every button.
    pub nav: &'a ToolbarNav,
    /// The window's state, for command availability.
    pub app: &'a crate::app_state::AppState,
    /// Whether the sidebar is on screen.
    pub sidebar_open: bool,
    /// Whether the inspector is on screen.
    pub inspector_open: bool,
    /// The chosen appearance.
    pub theme_pref: ThemePref,
    /// A command button was activated.
    pub on_command: CommandHandler,
    /// An appearance segment was activated.
    pub on_theme: ThemeHandler,
}

impl ToolbarContext<'_> {
    /// One button for the command `id`, or `None` if it is hidden, unknown or has no icon.
    fn command_button(&self, id: &str, cx: &App) -> Option<ToolButton> {
        let spec = commands::get(id)?;
        let mut button =
            ToolButton::new(format!("tool-{id}"), spec.icon?, spec.title, *self.colors)
                .nav(self.nav)
                .shortcut(widgets::shortcut_for_action((spec.action)().as_ref(), cx));
        // The panel toggles show whether their panel is on screen.
        button = match spec.id.as_str() {
            "view.toggle_sidebar" => button.selected(self.sidebar_open),
            "view.toggle_inspector" => button.selected(self.inspector_open),
            _ => button,
        };
        let button = match (spec.availability)(self.app) {
            Availability::Hidden => return None,
            Availability::Disabled(reason) => button.disabled(Some(reason.into())),
            Availability::Enabled => button,
        };
        let on_command = Rc::clone(&self.on_command);
        Some(button.on_click(move |window, cx| on_command(spec, window, cx)))
    }

    fn group(&self, group: &ToolbarGroup, cx: &App) -> gpui::Stateful<gpui::Div> {
        let mut g = toolbar::group(group.id, group.label);
        if group.select_first {
            g = g.child(
                ToolButton::new("tool-select", Glyph::Select, "Select", *self.colors)
                    .nav(self.nav)
                    .selected(self.app.active_tool == ActiveTool::Select),
            );
        }
        for id in group.ids {
            if let Some(b) = self.command_button(id, cx) {
                g = g.child(b);
            }
        }
        g
    }

    /// The groups right of the title: the sidebar toggle, the Select mode and modeling commands,
    /// and Export behind a divider. Call this before [`ToolbarContext::trailing`]: buttons
    /// register for arrow navigation in build order.
    pub fn leading(&self, window: &Window, cx: &App) -> impl IntoElement {
        self.nav.begin(window);
        let mut row = div().flex().items_center().gap(px(tokens::SPACE_6));
        for group in commands::surfaces::TOOLBAR_LEADING {
            if group.divider_before {
                row = row.child(toolbar::divider(self.colors, window));
            }
            row = row.child(self.group(group, cx));
        }
        row
    }

    /// The groups at the trailing edge: appearance, then the command palette and inspector toggle.
    pub fn trailing(&self, cx: &App) -> impl IntoElement {
        // The registry supplies each segment's glyph; the appearance it stands for and its label
        // are fixed here (the label is the segment's tooltip and accessibility name).
        let choices: Vec<(ThemePref, Segment)> = commands::surfaces::TOOLBAR_THEME
            .iter()
            .filter_map(|id| {
                let spec = commands::get(id)?;
                let (pref, label) = match spec.id.as_str() {
                    "app.theme_system" => (ThemePref::System, "Match system"),
                    "app.theme_light" => (ThemePref::Light, "Light"),
                    "app.theme_dark" => (ThemePref::Dark, "Dark"),
                    _ => return None,
                };
                Some((pref, Segment::icon(spec.icon?, label)))
            })
            .collect();
        let selected = choices
            .iter()
            .position(|(p, _)| *p == self.theme_pref)
            .unwrap_or(usize::MAX);
        let prefs: Vec<ThemePref> = choices.iter().map(|(p, _)| *p).collect();
        let on_theme = Rc::clone(&self.on_theme);
        let segments = SegmentedControl::new(
            "theme",
            "Appearance",
            choices.into_iter().map(|(_, s)| s).collect(),
            selected,
            *self.colors,
        )
        .nav(self.nav)
        .on_change(move |i, window, cx| {
            if let Some(pref) = prefs.get(i) {
                on_theme(*pref, window, cx);
            }
        });
        // A tinted control needs more air than two plain buttons: space.8 to the View group.
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_8))
            .child(segments);
        for group in commands::surfaces::TOOLBAR_TRAILING {
            row = row.child(self.group(group, cx));
        }
        row
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;
    use crate::app_state::{AppState, SettingsHandle};
    use cad_ui::theme;
    use cad_ui::tokens::Material;
    use gpui::{AppContext as _, Context, Entity, Render, TestAppContext, VisualTestContext};
    use serde_json::Value;

    /// The real toolbar composition in a bare window: no `Workspace` (it needs a native
    /// viewport), but the same `ToolbarContext` the window uses.
    struct Bar {
        nav: ToolbarNav,
        app: Entity<AppState>,
        theme: Rc<std::cell::Cell<ThemePref>>,
        sidebar_open: bool,
    }

    impl Render for Bar {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = theme::colors(false, Material::Opaque);
            let ctx = ToolbarContext {
                colors: &colors,
                nav: &self.nav,
                app: self.app.read(cx),
                sidebar_open: self.sidebar_open,
                inspector_open: true,
                theme_pref: self.theme.get(),
                on_command: Rc::new(|_, _, _| {}),
                on_theme: {
                    let theme = Rc::clone(&self.theme);
                    Rc::new(move |pref, window, _| {
                        theme.set(pref);
                        window.refresh();
                    })
                },
            };
            div()
                .flex()
                .gap(px(tokens::SPACE_6))
                .child(ctx.leading(window, cx))
                .child(ctx.trailing(cx))
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Bar>, &mut VisualTestContext) {
        cx.update(cad_ui::widgets::init);
        let app = cx.new(|cx| AppState::new(SettingsHandle::default(), cx));
        let (root, vcx) = cx.add_window_view(|window, cx| {
            let bar = cx.new(|_| Bar {
                nav: ToolbarNav::new(),
                app,
                theme: Rc::new(std::cell::Cell::new(ThemePref::System)),
                sidebar_open: true,
            });
            cad_ui::widgets::Root::new(bar, window, cx)
        });
        vcx.simulate_resize(gpui::size(px(960.), px(80.)));
        vcx.simulate_accessibility_activation();
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        let bar = root
            .read_with(vcx, |r, _| r.view().clone())
            .downcast::<Bar>()
            .expect("bar");
        (bar, vcx)
    }

    /// The focused node as `Role:label`.
    fn focus(vcx: &mut VisualTestContext) -> String {
        let json = vcx
            .update(|w, _| w.debug_a11y_tree_json())
            .expect("accessibility is active");
        let tree: Value = serde_json::from_str(&json).expect("json");
        let id = tree["gpui_focus"].as_str().unwrap_or("");
        let n = &tree["nodes"][id];
        format!(
            "{}:{}",
            n["aria"]["role"].as_str().unwrap_or(""),
            n["aria"]["label"].as_str().unwrap_or("")
        )
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) -> String {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
        focus(vcx)
    }

    /// B1: the window's real toolbar is one Tab stop and arrows visit every enabled button in
    /// visual order, skipping the commands that are not available yet.
    #[gpui::test]
    fn the_real_toolbar_is_one_tab_stop_with_arrow_navigation(cx: &mut TestAppContext) {
        let (bar, vcx) = open(cx);
        assert_eq!(press(vcx, "tab"), "Button:Toggle sidebar");
        // The appearance control is one entry (focus enters on the selected segment, "Match
        // system"); its own arrows change the selection, and Right at the last segment hands focus
        // on to the Command palette button.
        assert_eq!(press(vcx, "right"), "Button:Select");
        assert_eq!(press(vcx, "right"), "RadioButton:Match system");
        assert_eq!(press(vcx, "right"), "RadioButton:Light");
        assert_eq!(press(vcx, "right"), "RadioButton:Dark");
        // The arrows inside the control reached the app's handler: Dark is now chosen.
        assert_eq!(bar.read_with(vcx, |b, _| b.theme.get()), ThemePref::Dark);
        assert_eq!(press(vcx, "right"), "Button:Command palette");
        assert_eq!(press(vcx, "right"), "Button:Toggle inspector");
        assert_eq!(press(vcx, "right"), "Button:Toggle inspector", "no wrap");
        // Tab leaves the toolbar: with nothing else focusable it wraps back to the one stop.
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push(press(vcx, "tab"));
        }
        assert!(
            seen.iter().all(|f| f == "Button:Toggle inspector"),
            "more than one Tab stop in the toolbar: {seen:?}"
        );
    }

    /// S4: the panel toggles are selectable and show their panel's state.
    #[gpui::test]
    fn panel_toggles_expose_their_state(cx: &mut TestAppContext) {
        let (bar, vcx) = open(cx);
        let selected = |vcx: &mut VisualTestContext, name: &str| {
            let json = vcx.update(|w, _| w.debug_a11y_tree_json()).expect("tree");
            let tree: Value = serde_json::from_str(&json).expect("json");
            tree["nodes"]
                .as_object()
                .expect("nodes")
                .values()
                .find(|n| n["aria"]["label"] == name)
                .map(|n| n["aria"]["selected"].clone())
        };
        assert_eq!(selected(vcx, "Toggle sidebar"), Some(Value::Bool(true)));
        bar.update(vcx, |b, _| b.sidebar_open = false);
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        assert_eq!(selected(vcx, "Toggle sidebar"), Some(Value::Bool(false)));
        // Commands that are not toggles or tools expose no selected state at all.
        assert_eq!(selected(vcx, "Extrude"), Some(Value::Null));
        assert_eq!(selected(vcx, "Command palette"), Some(Value::Null));
    }
}
