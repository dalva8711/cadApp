//! Context menu and popover tests (task 2.28): goldens of both open in both themes; the arrows,
//! Home, End, typing, Return and Escape; clicks on items, dimmed items and outside; Tab staying
//! in the menu; focus returning to a popover's trigger; staying inside the window; and the
//! accessibility roles.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test menu`.
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use cad_ui::menu::{ContextMenu, MenuEntry, MenuEvent, MenuItem};
use cad_ui::popover::{GAP, Popover, PopoverEvent, WINDOW_MARGIN};
use cad_ui::theme::{self, Colors, TypeStyle as _};
use cad_ui::tokens::{self, Material};
use cad_ui::widgets;
use gpui::{
    AppContext as _, Bounds, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    Modifiers, ParentElement as _, Pixels, Point, Render, Role, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestAppContext, VisualTestContext, Window, div, point,
    prelude::FluentBuilder as _, px, size,
};
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
};

const SIZE: (f32, f32) = (400.0, 260.0);
/// Where the trigger sits.
const TRIGGER: (f32, f32, f32, f32) = (24.0, 24.0, 80.0, 28.0);

fn entries() -> Vec<MenuEntry> {
    let item = |id: &'static str, title: &'static str, keys: Option<&'static str>, off: bool| {
        MenuEntry::Item(MenuItem {
            id: id.into(),
            title: title.into(),
            shortcut: keys.map(Into::into),
            unavailable: off.then(|| "Available in a later version".into()),
        })
    };
    vec![
        item("feature.extrude", "Extrude", None, true),
        MenuEntry::Separator,
        item("view.zoom_to_fit", "Zoom to fit", Some("⌘0"), false),
        item(
            "view.toggle_inspector",
            "Hide inspector",
            Some("⌥⌘I"),
            false,
        ),
    ]
}

/// The popover's content: a line of text and a focusable field-like box.
struct Content {
    colors: Colors,
    field: FocusHandle,
}

impl Render for Content {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(200.0))
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .type_step(tokens::TYPE_BODY)
            .text_color(self.colors.text_primary)
            .child("Grid spacing")
            .child(
                div()
                    .id("field")
                    .role(Role::Button)
                    .aria_label("Field")
                    .track_focus(&self.field.clone().tab_stop(true))
                    .h(px(tokens::SIZE_CONTROL_REGULAR))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(self.colors.control_fill),
            )
    }
}

/// A window with a trigger button and whatever is open.
struct Host {
    colors: Colors,
    trigger: FocusHandle,
    menu: Option<Entity<ContextMenu>>,
    popover: Option<Entity<Popover>>,
    log: Rc<RefCell<Vec<MenuEvent>>>,
    /// Presses that reached what is behind.
    behind: Rc<RefCell<u32>>,
    subscription: Option<Subscription>,
}

impl Host {
    fn new(scheme: Scheme, cx: &mut Context<Self>) -> Self {
        Self {
            colors: theme::colors(scheme == Scheme::Dark, Material::Opaque),
            trigger: cx.focus_handle(),
            menu: None,
            popover: None,
            log: Rc::default(),
            behind: Rc::default(),
            subscription: None,
        }
    }

    fn open_menu(
        &mut self,
        at: Point<Pixels>,
        keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let colors = self.colors;
        let menu =
            cx.new(|cx| ContextMenu::new("Bracket", entries(), at, keyboard, colors, window, cx));
        self.subscription = Some(cx.subscribe(&menu, |this, _, event: &MenuEvent, cx| {
            this.log.borrow_mut().push(event.clone());
            this.menu = None;
            cx.notify();
        }));
        self.menu = Some(menu);
        cx.notify();
    }

    fn open_popover(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let colors = self.colors;
        let content = cx.new(|cx| Content {
            colors,
            field: cx.focus_handle(),
        });
        let trigger = self.trigger.clone();
        let popover =
            cx.new(|cx| Popover::new("Grid", bounds, trigger, content.into(), colors, window, cx));
        self.subscription = Some(cx.subscribe(&popover, |this, _, _: &PopoverEvent, cx| {
            this.popover = None;
            cx.notify();
        }));
        self.popover = Some(popover);
        cx.notify();
    }
}

fn trigger_bounds() -> Bounds<Pixels> {
    let (x, y, w, h) = TRIGGER;
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = trigger_bounds();
        let c = self.colors;
        let behind = Rc::clone(&self.behind);
        div()
            .id("host")
            .size_full()
            .relative()
            .bg(c.surface_window)
            .font_family(".SystemUIFont")
            .on_any_mouse_down(move |_, _, _| *behind.borrow_mut() += 1)
            .child(
                div()
                    .id("trigger")
                    .role(Role::Button)
                    .aria_label("Grid")
                    .track_focus(&self.trigger.clone().tab_stop(true))
                    .absolute()
                    .left(at.left())
                    .top(at.top())
                    .w(at.size.width)
                    .h(at.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(c.control_fill)
                    .type_step(tokens::TYPE_BODY)
                    .text_color(c.text_primary)
                    .child("Grid"),
            )
            .when_some(self.menu.clone(), gpui::ParentElement::child)
            .when_some(self.popover.clone(), gpui::ParentElement::child)
    }
}

fn init(cx: &mut gpui::App, _: Scheme) {
    widgets::init(cx);
    // The fade is frame-timed; goldens take the instant path.
    cx.set_reduce_motion(true);
}

fn golden_of(name: &str, open: fn(&mut Host, &mut Window, &mut Context<Host>)) {
    golden::assert_golden(
        "menu",
        name,
        &GoldenSpec::new(SIZE),
        &init,
        &move |s, w, cx| {
            cx.new(|cx| {
                let mut host = Host::new(s, cx);
                open(&mut host, w, cx);
                host
            })
        },
    );
}

#[test]
fn golden_context_menu() {
    golden_of("context-menu", |h, w, cx| {
        h.open_menu(point(px(80.0), px(40.0)), true, w, cx);
    });
}

#[test]
fn golden_popover() {
    golden_of("popover", |h, w, cx| {
        h.open_popover(trigger_bounds(), w, cx);
    });
}

struct Open<'a> {
    host: Entity<Host>,
    vcx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Open<'_> {
    cx.update(|cx| init(cx, Scheme::Light));
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let host = cx.new(|cx| Host::new(Scheme::Light, cx));
        widgets::Root::new(host, window, cx)
    });
    vcx.simulate_resize(size(px(SIZE.0), px(SIZE.1)));
    let host = root.read_with(&*vcx, |root, _| root.view().clone());
    let host = host.downcast::<Host>().expect("host");
    vcx.update(|w, cx| {
        w.activate_window();
        host.read(cx).trigger.clone().focus(w, cx);
    });
    vcx.run_until_parked();
    a11y::activate(vcx);
    Open { host, vcx }
}

impl Open<'_> {
    fn menu(&mut self, keyboard: bool) {
        let host = self.host.clone();
        self.vcx.update(|w, cx| {
            host.update(cx, |h, cx| {
                h.open_menu(point(px(80.0), px(40.0)), keyboard, w, cx);
            });
        });
        self.settle();
    }

    fn popover(&mut self, bounds: Bounds<Pixels>) {
        let host = self.host.clone();
        self.vcx
            .update(|w, cx| host.update(cx, |h, cx| h.open_popover(bounds, w, cx)));
        self.settle();
    }

    fn settle(&mut self) {
        self.vcx.run_until_parked();
        self.vcx.update(|w, _| w.refresh());
        self.vcx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.vcx.simulate_keystrokes(keys);
        self.settle();
    }

    fn selected(&self) -> Option<String> {
        self.host.read_with(&*self.vcx, |h, cx| {
            let menu = h.menu.as_ref()?.read(cx);
            menu.selected_id().map(str::to_owned)
        })
    }

    fn log(&self) -> Vec<MenuEvent> {
        self.host
            .read_with(&*self.vcx, |h, _| h.log.borrow().clone())
    }

    fn click(&mut self, selector: &'static str) {
        let at = self.vcx.debug_bounds(selector).expect(selector).center();
        self.vcx.simulate_click(at, Modifiers::none());
        self.settle();
    }

    fn trigger_focused(&mut self) -> bool {
        let host = self.host.clone();
        self.vcx.update(|w, cx| host.read(cx).trigger.is_focused(w))
    }
}

const ZOOM: &str = "view.zoom_to_fit";
const INSPECTOR: &str = "view.toggle_inspector";

#[gpui::test]
fn the_keyboard_moves_over_items_that_can_run_and_runs_one(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.menu(true);
    // Extrude is dimmed, and the separator is no stop.
    assert_eq!(o.selected().as_deref(), Some(ZOOM));
    o.keys("down");
    assert_eq!(o.selected().as_deref(), Some(INSPECTOR));
    o.keys("down");
    assert_eq!(o.selected().as_deref(), Some(ZOOM), "wraps");
    o.keys("end");
    assert_eq!(o.selected().as_deref(), Some(INSPECTOR));
    o.keys("home");
    assert_eq!(o.selected().as_deref(), Some(ZOOM));
    o.keys("h");
    assert_eq!(o.selected().as_deref(), Some(INSPECTOR), "type-ahead");
    o.keys("tab shift-tab");
    assert_eq!(o.selected().as_deref(), Some(INSPECTOR), "Tab stays");
    o.keys("enter");
    assert_eq!(o.log(), [MenuEvent::Run(INSPECTOR.into())]);
}

#[gpui::test]
fn space_runs_the_item_unless_it_continues_a_title(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.menu(true);
    o.keys("h i space");
    assert_eq!(o.log(), [MenuEvent::Run(INSPECTOR.into())]);
}

#[gpui::test]
fn from_the_mouse_nothing_is_highlighted_until_a_key_or_the_pointer(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.menu(false);
    assert_eq!(o.selected(), None);
    o.keys("enter");
    assert!(o.log().is_empty(), "nothing to run yet");
    o.keys("up");
    assert_eq!(o.selected().as_deref(), Some(INSPECTOR));
    let at = o.vcx.debug_bounds("menu-item-2").expect("zoom").center();
    o.vcx.simulate_mouse_move(at, None, Modifiers::none());
    o.settle();
    assert_eq!(o.selected().as_deref(), Some(ZOOM));
    o.click("menu-item-2");
    assert_eq!(o.log(), [MenuEvent::Run(ZOOM.into())]);
}

#[gpui::test]
fn escape_and_a_press_outside_dismiss_and_do_nothing_else(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.menu(true);
    o.keys("escape");
    assert_eq!(o.log(), [MenuEvent::Dismiss]);
    o.menu(false);
    o.vcx
        .simulate_click(point(px(390.0), px(250.0)), Modifiers::none());
    o.settle();
    assert_eq!(o.log().len(), 2);
    assert!(o.host.read_with(&*o.vcx, |h, _| h.menu.is_none()));
    let behind = o.host.read_with(&*o.vcx, |h, _| *h.behind.borrow());
    assert_eq!(behind, 0, "the press went no further");
}

#[gpui::test]
fn a_dimmed_item_does_nothing_and_says_why(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.menu(false);
    o.click("menu-item-0");
    assert!(o.log().is_empty(), "still open, nothing ran");
    let tree = a11y::tree(o.vcx);
    a11y::assert_a11y(&tree, "Menu", "Bracket", &State::default());
    let (_, node) = tree.find("MenuItem", "Extrude").expect("extrude");
    assert_eq!(
        node["aria"]["description"].as_str(),
        Some("Unavailable. Available in a later version")
    );
    let (_, node) = tree.find("MenuItem", "Zoom to fit").expect("zoom");
    assert_eq!(node["aria"]["description"].as_str(), Some("⌘0"));
    a11y::assert_no_unlabeled(&tree);
    o.keys("down");
    assert_eq!(
        a11y::tree(o.vcx).active_descendant().as_deref(),
        Some("MenuItem:Zoom to fit")
    );
}

/// Opened in the far corner, the whole menu is still inside the window.
#[gpui::test]
fn a_menu_near_the_edge_stays_in_the_window(cx: &mut TestAppContext) {
    let mut o = open(cx);
    let host = o.host.clone();
    o.vcx.update(|w, cx| {
        host.update(cx, |h, cx| {
            h.open_menu(point(px(SIZE.0 - 4.0), px(SIZE.1 - 4.0)), false, w, cx);
        });
    });
    o.settle();
    let b = o.vcx.debug_bounds("context-menu").expect("menu");
    assert!(f32::from(b.right()) <= SIZE.0 - WINDOW_MARGIN + 0.5);
    assert!(f32::from(b.bottom()) <= SIZE.1 - WINDOW_MARGIN + 0.5);
    assert!(f32::from(b.left()) >= 0.0 && f32::from(b.top()) >= 0.0);
}

/// Acceptance (2.28): Escape closes the popover and focus returns to its trigger.
#[gpui::test]
fn escape_closes_the_popover_and_focus_returns_to_its_trigger(cx: &mut TestAppContext) {
    let mut o = open(cx);
    assert!(o.trigger_focused());
    o.popover(trigger_bounds());
    assert!(!o.trigger_focused(), "the popover has focus");
    let tree = a11y::tree(o.vcx);
    assert!(
        tree.find("Dialog", "Grid").is_some(),
        "named by its trigger"
    );
    // From a control inside it as well.
    o.keys("tab");
    assert_eq!(a11y::tree(o.vcx).focus().as_deref(), Some("Button:Field"));
    o.keys("escape");
    assert!(o.host.read_with(&*o.vcx, |h, _| h.popover.is_none()));
    assert!(o.trigger_focused());
}

#[gpui::test]
fn a_press_outside_closes_the_popover_but_one_inside_does_not(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.popover(trigger_bounds());
    o.click("popover");
    assert!(o.host.read_with(&*o.vcx, |h, _| h.popover.is_some()));
    o.vcx
        .simulate_click(point(px(390.0), px(250.0)), Modifiers::none());
    o.settle();
    assert!(o.host.read_with(&*o.vcx, |h, _| h.popover.is_none()));
    assert!(o.trigger_focused());
}

/// Focus moved elsewhere by something else: the popover closes and leaves it there.
#[gpui::test]
fn the_popover_closes_when_focus_leaves_and_does_not_pull_it_back(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.popover(trigger_bounds());
    let elsewhere = o.vcx.update(|w, cx| {
        let handle = cx.focus_handle();
        handle.focus(w, cx);
        handle
    });
    o.settle();
    assert!(o.host.read_with(&*o.vcx, |h, _| h.popover.is_none()));
    assert!(o.vcx.update(|w, _| elsewhere.is_focused(w)));
}

/// Below the trigger with a gap; above it when there is no room below.
#[gpui::test]
fn the_popover_sits_below_its_trigger_or_flips_above(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.popover(trigger_bounds());
    let b = o.vcx.debug_bounds("popover").expect("popover");
    let gap = f32::from(b.top()) - f32::from(trigger_bounds().bottom());
    assert!((gap - GAP).abs() < 1.0, "gap {gap}");
    o.keys("escape");
    let low = Bounds::new(point(px(24.0), px(220.0)), size(px(80.0), px(28.0)));
    o.popover(low);
    let b = o.vcx.debug_bounds("popover").expect("popover");
    let gap = f32::from(low.top()) - f32::from(b.bottom());
    assert!((gap - GAP).abs() < 1.0, "flipped, gap {gap}");
}

/// The user looks at another app: the popover is still open, with focus, when they return.
#[gpui::test]
fn leaving_the_window_keeps_the_popover_and_its_focus(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.popover(trigger_bounds());
    o.keys("tab");
    o.vcx.deactivate_window();
    o.settle();
    assert!(o.host.read_with(&*o.vcx, |h, _| h.popover.is_some()));
    o.vcx.update(|w, _| w.activate_window());
    o.settle();
    assert_eq!(a11y::tree(o.vcx).focus().as_deref(), Some("Button:Field"));
    o.keys("escape");
    assert!(o.trigger_focused());
}

#[gpui::test]
fn leaving_the_window_dismisses_a_menu_once(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.menu(true);
    o.vcx.deactivate_window();
    o.settle();
    assert_eq!(o.log(), [MenuEvent::Dismiss]);
}
