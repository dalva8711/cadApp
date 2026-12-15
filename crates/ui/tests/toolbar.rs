//! Toolbar button, group and divider tests (task 2.21): the state gallery in both themes, the
//! full title band, 28 pt hit targets, accessibility names, and the selected-glyph contrast.
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test toolbar`.
//! Debug builds only (the forced-state override is `cfg(debug_assertions)`).
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

mod support;

use cad_ui::debug_states::forced;
use cad_ui::shell::{Layout, LayoutRequest, PanelIntent, RegionBounds, Shell, ShellFocus};
use cad_ui::theme::{self, Colors};
use cad_ui::tokens::{self, Material};
use cad_ui::toolbar::{HitRects, ToolButton, look};
use cad_ui::widgets::{self, Glyph};
use gpui::{
    AppContext as _, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, TestAppContext, Window, div, px, size,
};
use std::rc::Rc;
use support::{
    Scheme,
    a11y::{self, State},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
    toolbar_fx::{EXPORT, INSPECTOR, PALETTE, SIDEBAR, TOOLS, ToolbarFx},
};

// ---------------------------------------------------------------------------------------------
// The state gallery

const GALLERY: (f32, f32) = (480.0, 76.0);

/// Every state of the tool button on the toolbar surface, in a fixed order.
struct Gallery {
    colors: Colors,
}

impl Gallery {
    fn new(scheme: Scheme) -> Self {
        Self {
            colors: theme::colors(scheme == Scheme::Dark, Material::Opaque),
        }
    }
}

/// `(id suffix, state, selected)` for the tool buttons, left to right.
const TOOL_STATES: &[(&str, VisualState, bool)] = &[
    ("rest", VisualState::Rest, false),
    ("hover", VisualState::Hover, false),
    ("pressed", VisualState::Pressed, false),
    ("focus", VisualState::Focus, false),
    ("selected", VisualState::Rest, true),
    ("selected-hover", VisualState::Hover, true),
    ("selected-pressed", VisualState::Pressed, true),
    ("selected-focus", VisualState::Focus, true),
    ("disabled", VisualState::Disabled, false),
];

fn force_gallery(cx: &mut gpui::App) {
    for (name, state, _) in TOOL_STATES {
        force(cx, &format!("gt-{name}"), *state);
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        div()
            .size_full()
            .bg(c.surface_toolbar_opaque)
            .p(px(tokens::SPACE_6))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_4))
                    .children(TOOL_STATES.iter().map(move |(name, _, selected)| {
                        ToolButton::new(
                            format!("gt-{name}"),
                            Glyph::Extrude,
                            (*name).to_string(),
                            c,
                        )
                        .selected(*selected)
                    })),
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
        "toolbar",
        "states",
        &GoldenSpec::new(GALLERY),
        &init,
        &|s, _, cx| cx.new(|_| Gallery::new(s)),
    );
}

// ---------------------------------------------------------------------------------------------
// Tooltips

const TOOLTIPS: (f32, f32) = (360.0, 200.0);

/// The tooltip content as the buttons build it, laid out on the toolbar surface: a name with a
/// shortcut, a name alone, and a dimmed command with its reason.
struct Tooltips {
    colors: Colors,
}

impl Render for Tooltips {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let tip = |label: &'static str,
                   keys: Option<&'static str>,
                   note: Option<&'static str>,
                   window: &mut Window,
                   cx: &mut Context<Self>| {
            widgets::tooltip(
                c,
                label.into(),
                keys.map(Into::into),
                note.map(Into::into),
                window,
                cx,
            )
        };
        let a = tip("Toggle sidebar", Some("⌃⌘S"), None, window, cx);
        let b = tip("Select", None, None, window, cx);
        let d = tip(
            "Extrude",
            Some("⌘E"),
            Some("Available in a later version"),
            window,
            cx,
        );
        div()
            .size_full()
            .bg(c.surface_toolbar_opaque)
            .p(px(tokens::SPACE_4))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(tokens::SPACE_2))
            .child(a)
            .child(b)
            .child(d)
    }
}

#[test]
fn golden_tooltips() {
    let init = |cx: &mut gpui::App, _: Scheme| widgets::init(cx);
    golden::assert_golden(
        "toolbar",
        "tooltips",
        &GoldenSpec::new(TOOLTIPS),
        &init,
        &|s, w, cx| {
            cx.new(|cx| {
                // The tooltip draws with the component theme, so apply it as the app does.
                theme::apply_theme(s == Scheme::Dark, Material::Opaque, w, cx);
                Tooltips {
                    colors: theme::colors(s == Scheme::Dark, Material::Opaque),
                }
            })
        },
    );
}

// ---------------------------------------------------------------------------------------------
// The full band

const BAND: (f32, f32) = (960.0, 160.0);

/// The title band as the app builds it, inside the real shell.
struct Band {
    colors: Colors,
    focus: ShellFocus,
    bounds: RegionBounds,
    fx: ToolbarFx,
    sidebar_open: bool,
}

impl Band {
    fn new(scheme: Scheme, cx: &mut Context<Self>) -> Self {
        Self {
            colors: theme::colors(scheme == Scheme::Dark, Material::Opaque),
            focus: ShellFocus {
                toolbar: cx.focus_handle(),
                sidebar: cx.focus_handle(),
                inspector: cx.focus_handle(),
                timeline: cx.focus_handle(),
                timeline_header: cx.focus_handle(),
            },
            bounds: RegionBounds::default(),
            fx: ToolbarFx::default(),
            sidebar_open: true,
        }
    }
}

impl Render for Band {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let leading = self.fx.leading(&c, window, self.sidebar_open);
        let trailing = self.fx.trailing(&c, true);
        let layout = Layout::compute(LayoutRequest {
            window: BAND,
            sidebar: PanelIntent::Closed,
            inspector: PanelIntent::Closed,
            timeline: PanelIntent::Closed,
            sidebar_width: tokens::SIDEBAR_WIDTH,
            inspector_width: tokens::INSPECTOR_WIDTH,
        });
        Shell::new(
            c,
            "Untitled",
            layout,
            self.focus.clone(),
            self.bounds.clone(),
            Rc::new(|_, _, _| {}),
        )
        .toolbar(leading)
        .toolbar_trailing(trailing)
    }
}

fn band_view(scheme: Scheme, cx: &mut gpui::App) -> gpui::Entity<Band> {
    cx.new(|cx| Band::new(scheme, cx))
}

#[test]
fn golden_band() {
    let init = |cx: &mut gpui::App, _: Scheme| widgets::init(cx);
    golden::assert_golden(
        "toolbar",
        "band-960",
        &GoldenSpec::new(BAND),
        &init,
        &|s, w, cx| {
            let v = band_view(s, cx);
            cx.new(|cx| gpui_component::Root::new(v, w, cx))
        },
    );
}

/// The band with the Select tool in keyboard focus (forced) and a hover on Revolve, to see the
/// ring in the real band, where its 4 pt margin must not be clipped.
#[test]
fn golden_band_focus_ring() {
    let init = |cx: &mut gpui::App, _: Scheme| {
        widgets::init(cx);
        force(cx, "tool-select", VisualState::Focus);
        force(cx, "tool-inspector", VisualState::Focus);
    };
    golden::assert_golden(
        "toolbar",
        "band-focus-960",
        &GoldenSpec::new(BAND),
        &init,
        &|s, w, cx| {
            let v = band_view(s, cx);
            cx.new(|cx| gpui_component::Root::new(v, w, cx))
        },
    );
}

fn window(
    cx: &mut TestAppContext,
    scheme: Scheme,
) -> (gpui::Entity<Band>, &mut gpui::VisualTestContext) {
    cx.update(widgets::init);
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let v = band_view(scheme, cx);
        gpui_component::Root::new(v, window, cx)
    });
    vcx.simulate_resize(size(px(BAND.0), px(BAND.1)));
    vcx.run_until_parked();
    a11y::activate(vcx);
    let view = root.read_with(vcx, |r, _| r.view().clone());
    (view.downcast::<Band>().expect("band view"), vcx)
}

const ALL_IDS: &[&str] = &[
    "tool-sidebar",
    "tool-select",
    "tool-sketch",
    "tool-extrude",
    "tool-revolve",
    "tool-fillet",
    "tool-export",
    "theme-0",
    "theme-1",
    "theme-2",
    "tool-palette",
    "tool-inspector",
];

/// Acceptance: every hit rectangle is at least 28 pt in both directions, the buttons do not
/// overlap, and the group gaps follow section 10.2.
#[gpui::test]
fn every_hit_rectangle_is_at_least_28_pt(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (_, vcx) = window(cx, Scheme::Light);
    // The thumb overlaps its segment by design; it has its own tests in `segmented.rs`.
    let all: Vec<_> = rects
        .all()
        .into_iter()
        .filter(|(k, _)| !k.ends_with(":thumb"))
        .collect();
    let ids: Vec<&str> = all.iter().map(|(k, _)| k.as_str()).collect();
    for want in ALL_IDS {
        assert!(ids.contains(want), "no hit rectangle for {want}: {ids:?}");
    }
    assert_eq!(all.len(), ALL_IDS.len(), "{ids:?}");
    for (id, b) in &all {
        assert!(
            f32::from(b.size.width) >= tokens::SIZE_CONTROL_REGULAR - 0.01
                && f32::from(b.size.height) >= tokens::SIZE_CONTROL_REGULAR - 0.01,
            "{id}: hit rectangle {:?} is under 28 pt",
            b.size
        );
    }
    for (i, (ia, a)) in all.iter().enumerate() {
        for (ib, b) in all.iter().skip(i + 1) {
            assert!(!a.intersects(b), "{ia} {a:?} overlaps {ib} {b:?}");
        }
    }
    // Buttons in one group are `space.2` apart; the Export divider sits `space.6` from each side.
    let get = |id: &str| all.iter().find(|(k, _)| k == id).expect(id).1;
    let gap = |a: &str, b: &str| f32::from(get(b).left()) - f32::from(get(a).right());
    assert!((gap("tool-select", "tool-sketch") - tokens::SPACE_2).abs() < 0.01);
    assert!((gap("tool-fillet", "tool-export") - (2.0 * tokens::SPACE_6 + 1.0)).abs() < 1.0);
    assert!((gap("tool-sidebar", "tool-select") - tokens::SPACE_6).abs() < 0.01);
    // Every button is vertically centred in the band.
    for (id, b) in &all {
        let mid = f32::from(b.center().y);
        assert!(
            (mid - tokens::TOOLBAR_HEIGHT / 2.0).abs() < 1.0,
            "{id} centre {mid}"
        );
    }
    let _ = vcx;
}

/// Acceptance: every icon button has a non-empty accessibility name, the selected tool exposes
/// "selected", the shortcut and the disabled reason reach the tree, and groups are labelled.
#[gpui::test]
fn icon_buttons_are_named_and_expose_their_state(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Scheme::Light);
    let tree = a11y::tree(vcx);
    a11y::assert_no_unlabeled(&tree);
    let sel = State {
        selected: Some(true),
        ..State::default()
    };
    let unsel = State {
        selected: Some(false),
        ..State::default()
    };
    // Commands that are not tools, segments or toggles expose no selected state at all.
    for name in ["Extrude", "Command palette", "Export as STL…"] {
        let (_, n) = tree.find("Button", name).expect(name);
        assert!(n["aria"]["selected"].is_null(), "{name} is not selectable");
    }
    a11y::assert_a11y(&tree, "Button", "Toggle sidebar", &sel);
    a11y::assert_a11y(&tree, "Button", "Toggle inspector", &sel);
    a11y::assert_a11y(&tree, "Button", "Select", &sel);
    a11y::assert_a11y(&tree, "RadioButton", "Light", &sel);
    a11y::assert_a11y(&tree, "RadioButton", "Dark", &unsel);
    assert!(tree.find("RadioGroup", "Appearance").is_some());
    for (_, label, ..) in std::iter::once(&SIDEBAR)
        .chain(TOOLS)
        .chain([&EXPORT, &PALETTE, &INSPECTOR])
        .map(|i| (i.0, i.2))
    {
        assert!(tree.find("Button", label).is_some(), "button {label}");
    }
    for name in ["Sidebar", "Modeling tools", "Export", "View"] {
        assert!(tree.find("Group", name).is_some(), "group {name}");
    }
    let (_, extrude) = tree.find("Button", "Extrude").unwrap();
    assert_eq!(
        extrude["aria"]["description"],
        "Available in a later version"
    );
}

/// The toolbar is one Tab stop (the first enabled button until focus has moved inside it), and
/// the rest of the Tab order is untouched.
#[gpui::test]
fn the_toolbar_is_one_tab_stop(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Scheme::Light);
    let order = a11y::tab_order(vcx, 20);
    assert_eq!(order[0], "Button:Toggle sidebar", "{order:?}");
    let toolbar_stops: Vec<_> = order
        .iter()
        .filter(|f| is_button(f) && !f.contains("imeline"))
        .collect();
    assert_eq!(toolbar_stops.len(), 1, "{order:?}");
}

fn focused(vcx: &mut gpui::VisualTestContext) -> String {
    a11y::tree(vcx).focus().expect("a focus holder")
}

fn key(vcx: &mut gpui::VisualTestContext, keys: &str) -> String {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
    focused(vcx)
}

/// Spec 10.2: Left and Right move between the enabled buttons in visual order, dimmed buttons
/// are skipped, the ends do not wrap.
#[gpui::test]
fn arrow_keys_move_between_enabled_buttons(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Scheme::Light);
    assert_eq!(key(vcx, "tab"), "Button:Toggle sidebar");
    // The appearance control is one entry: focus enters on the selected segment (Light), its own
    // arrows change the selection, and Right on the last segment moves on to the next button.
    let forward = [
        "Button:Select",
        // Sketch, Extrude, Revolve, Fillet and Export are dimmed and skipped.
        "RadioButton:Light",
        "RadioButton:Dark",
        "Button:Command palette",
        "Button:Toggle inspector",
    ];
    for want in forward {
        assert_eq!(key(vcx, "right"), want);
    }
    assert_eq!(
        key(vcx, "right"),
        "Button:Toggle inspector",
        "no wrap at the end"
    );
    // Back through it: re-entering lands on the selected segment (Dark now), and Left on the
    // first segment hands focus to Select.
    for want in [
        "Button:Command palette",
        "RadioButton:Dark",
        "RadioButton:Light",
        "RadioButton:Match system",
        "Button:Select",
    ] {
        assert_eq!(key(vcx, "left"), want);
    }
    assert_eq!(key(vcx, "left"), "Button:Toggle sidebar");
    assert_eq!(
        key(vcx, "left"),
        "Button:Toggle sidebar",
        "no wrap at the start"
    );
    // Modified arrows are not the toolbar's.
    assert_eq!(key(vcx, "shift-right"), "Button:Toggle sidebar");
}

/// Tab leaves the toolbar, and coming back (Shift-Tab) lands on the button last used.
#[gpui::test]
fn tab_leaves_and_returns_to_the_last_button(cx: &mut TestAppContext) {
    let (_, vcx) = window(cx, Scheme::Light);
    key(vcx, "tab");
    assert_eq!(key(vcx, "right right right"), "RadioButton:Dark");
    let out = key(vcx, "tab");
    assert!(
        !out.starts_with("Button:") || out.contains("imeline"),
        "Tab stayed in the toolbar: {out}"
    );
    assert_eq!(key(vcx, "shift-tab"), "RadioButton:Dark");
    // Shift-Tab from the toolbar's one stop goes to the previous region's stop, not another button.
    let back = key(vcx, "shift-tab");
    assert!(!back.starts_with("RadioButton:Dark"), "{back}");
}

/// A click and Return both reach the handler of an enabled button, with arrows between them.
#[gpui::test]
fn enabled_buttons_activate_from_the_keyboard(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Scheme::Light);
    key(vcx, "tab");
    assert_eq!(key(vcx, "right"), "Button:Select");
    press(vcx, "enter");
    assert_eq!(
        view.read_with(vcx, |b, _| b.fx.clicks.borrow().clone()),
        ["select"]
    );
    press(vcx, "space");
    assert_eq!(
        view.read_with(vcx, |b, _| b.fx.clicks.borrow().clone()),
        ["select", "select"]
    );
    // Right skips the dimmed buttons, so Return can never reach their handlers.
    key(vcx, "right");
    press(vcx, "enter");
    assert_eq!(view.read_with(vcx, |b, _| b.fx.clicks.borrow().len()), 2);
}

/// A mouse click on the middle of button `id`: an enabled button fires, a dimmed one does not.
#[gpui::test]
fn mouse_clicks_fire_enabled_buttons_only(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (view, vcx) = window(cx, Scheme::Light);
    let centre = |id: &str| {
        rects
            .all()
            .iter()
            .find(|(k, _)| k == id)
            .expect(id)
            .1
            .center()
    };
    for id in ["tool-sketch", "tool-export", "tool-extrude"] {
        vcx.simulate_click(centre(id), gpui::Modifiers::none());
    }
    assert!(view.read_with(vcx, |b, _| b.fx.clicks.borrow().is_empty()));
    for id in ["tool-palette", "tool-inspector", "tool-sidebar"] {
        vcx.simulate_click(centre(id), gpui::Modifiers::none());
    }
    assert_eq!(
        view.read_with(vcx, |b, _| b.fx.clicks.borrow().clone()),
        ["palette", "inspector", "sidebar"]
    );
}

/// Presses and releases `key` (a keyboard click fires on key up).
fn press(vcx: &mut gpui::VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("keystroke");
    vcx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    vcx.simulate_event(gpui::KeyUpEvent { keystroke });
    vcx.run_until_parked();
}

// ---------------------------------------------------------------------------------------------
// Looks and contrast

fn rgb(c: Hsla) -> [f64; 3] {
    let c = c.to_rgb();
    [f64::from(c.r), f64::from(c.g), f64::from(c.b)]
}

/// Composites `top` (with its alpha) over the opaque `under`.
fn over(top: Hsla, under: [f64; 3]) -> [f64; 3] {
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

/// Acceptance: the selected tool's glyph reaches 3:1 over its tint, over the toolbar surface (opaque
/// and translucent over the lightest and darkest backdrops), in both themes, in every state it
/// can be painted in, and it is the accent colour (so a wrong colour is caught here).
#[test]
fn selected_glyph_has_at_least_3_to_1_contrast() {
    for dark in [false, true] {
        for material in [Material::Opaque, Material::Translucent] {
            let c = theme::colors(dark, material);
            let backdrops: Vec<[f64; 3]> = if material == Material::Opaque {
                vec![rgb(
                    theme::colors(dark, Material::Opaque).surface_toolbar_opaque
                )]
            } else {
                vec![[0.0; 3], [1.0; 3]]
            };
            for backdrop in backdrops {
                let surface = over(c.surface_toolbar, backdrop);
                for state in [
                    VisualState::Rest,
                    VisualState::Hover,
                    VisualState::Focus,
                    VisualState::Pressed,
                ] {
                    let l = look(&c, true, state);
                    assert_eq!(l.glyph, c.accent_text, "dark={dark} {state:?}");
                    let fill = over(l.fill.expect("selected has a fill"), surface);
                    let ratio = contrast(over(l.glyph, fill), fill);
                    assert!(
                        ratio >= 3.0,
                        "dark={dark} {material:?} {state:?}: selected glyph contrast {ratio:.2}"
                    );
                }
            }
        }
    }
}

/// The glyph of a resting, hovered, disabled and selected button, per section 8.
#[test]
fn looks_follow_the_state_matrix() {
    for dark in [false, true] {
        let c = theme::colors(dark, Material::Opaque);
        let rest = look(&c, false, VisualState::Rest);
        assert_eq!((rest.fill, rest.glyph), (None, c.text_secondary));
        let hover = look(&c, false, VisualState::Hover);
        assert_eq!(
            (hover.fill, hover.glyph),
            (Some(c.control_hover), c.text_primary)
        );
        let pressed = look(&c, false, VisualState::Pressed);
        assert_eq!(pressed.fill, Some(c.control_pressed));
        let off = look(&c, true, VisualState::Disabled);
        assert_eq!((off.fill, off.glyph), (None, c.text_disabled));
        let sel = look(&c, true, VisualState::Rest);
        assert_eq!(
            (sel.fill, sel.glyph),
            (Some(c.accent_subtle), c.accent_text)
        );
        // No two interaction washes are the same, so hover and pressed are distinguishable.
        assert_ne!(hover.fill, pressed.fill);
    }
}

/// The forced-state override reaches the buttons: the same button paints differently when forced.
#[test]
fn forcing_a_state_changes_the_pixels() {
    let spec = GoldenSpec::new(GALLERY);
    let shot = |forced_state: Option<VisualState>| {
        golden::capture(
            &spec,
            Scheme::Light,
            golden::default_assets(),
            &|cx, _| {
                widgets::init(cx);
                if let Some(s) = forced_state {
                    force(cx, "gt-rest", s);
                    assert_eq!(forced(cx, "gt-rest"), Some(s));
                }
            },
            &|s, _, cx| cx.new(|_| Gallery::new(s)),
        )
        .expect("capture")
        .image
    };
    let rest = shot(None);
    for s in [
        VisualState::Hover,
        VisualState::Pressed,
        VisualState::Focus,
        VisualState::Disabled,
    ] {
        assert!(!golden::compare(&rest, &shot(Some(s))).passes(0.0), "{s:?}");
    }
}

/// Review note (2.15): a wrapper with no label of its own must not borrow the name of the button
/// inside it.
struct Wrapped(Colors);
impl Render for Wrapped {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(
            div()
                .id("wrapper")
                .role(gpui::Role::Group)
                .child(ToolButton::new("only", Glyph::Select, "Select", self.0)),
        )
    }
}

#[gpui::test]
fn a_wrapper_does_not_borrow_its_buttons_name(cx: &mut TestAppContext) {
    cx.update(widgets::init);
    let (_, vcx) = cx.add_window_view(|window, cx| {
        let v = cx.new(|_| Wrapped(theme::colors(false, Material::Opaque)));
        gpui_component::Root::new(v, window, cx)
    });
    vcx.run_until_parked();
    a11y::activate(vcx);
    let tree = a11y::tree(vcx);
    assert!(tree.find("Button", "Select").is_some());
    assert!(
        tree.find("Group", "Select").is_none(),
        "the wrapper borrowed the button's name"
    );
}

fn centre_of(rects: &HitRects, id: &str) -> gpui::Point<gpui::Pixels> {
    rects
        .all()
        .iter()
        .find(|(k, _)| k == id)
        .expect(id)
        .1
        .center()
}

fn is_button(label: &str) -> bool {
    label.starts_with("Button:") || label.starts_with("RadioButton:")
}

fn toolbar_stops(order: &[String]) -> Vec<&String> {
    order
        .iter()
        .filter(|f| is_button(f) && !f.contains("imeline"))
        .collect()
}

/// A click moves the toolbar's Tab stop to the clicked button, still leaving exactly one stop,
/// and (macOS behaviour) does not take keyboard focus away from where it was.
#[gpui::test]
fn a_click_moves_the_tab_stop_without_taking_focus(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (_, vcx) = window(cx, Scheme::Light);
    assert_eq!(key(vcx, "tab"), "Button:Toggle sidebar");
    vcx.simulate_click(centre_of(&rects, "theme-2"), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        focused(vcx),
        "Button:Toggle sidebar",
        "the click took focus"
    );
    let order = a11y::tab_order(vcx, 20);
    assert_eq!(toolbar_stops(&order), ["RadioButton:Dark"], "{order:?}");
}

/// With nothing focused, a click still moves the stop and takes no focus.
#[gpui::test]
fn a_click_with_nothing_focused_leaves_nothing_focused(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (_, vcx) = window(cx, Scheme::Light);
    vcx.simulate_click(centre_of(&rects, "theme-1"), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(a11y::tree(vcx).focus().is_none());
    assert_eq!(key(vcx, "tab"), "RadioButton:Light");
}

/// S1: dimming the button that holds the stop and focus leaves one stop, and focus moves to it.
#[gpui::test]
fn dimming_the_focused_button_hands_over_the_stop_and_focus(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Scheme::Light);
    key(vcx, "tab");
    assert_eq!(key(vcx, "right"), "Button:Select");
    view.update(vcx, |b, cx| {
        b.fx.dimmed.borrow_mut().push("select");
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    // The stop (and focus) passes to the next enabled button.
    assert_eq!(focused(vcx), "RadioButton:Light", "focus on a dead handle");
    // Arrows skip the dimmed Select now.
    assert_eq!(key(vcx, "left"), "RadioButton:Match system");
    assert_eq!(key(vcx, "left"), "Button:Toggle sidebar");
    assert_eq!(key(vcx, "right"), "RadioButton:Match system");
    let order = a11y::tab_order(vcx, 20);
    assert_eq!(toolbar_stops(&order).len(), 1, "{order:?}");
}

/// Review (2.21): when the focused holder is dimmed and no enabled button is left, the pending
/// focus hand-over is dropped; a button enabled much later must not steal focus.
#[gpui::test]
fn a_late_enabled_button_does_not_steal_focus(cx: &mut TestAppContext) {
    const ALL: [&str; 5] = ["sidebar", "select", "theme", "palette", "inspector"];
    let (view, vcx) = window(cx, Scheme::Light);
    assert_eq!(key(vcx, "tab"), "Button:Toggle sidebar");
    view.update(vcx, |b, cx| {
        b.fx.dimmed.borrow_mut().extend(ALL);
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    // The user moves on (focus leaves the toolbar), then the buttons come back.
    vcx.update(gpui::Window::blur);
    view.update(vcx, |b, cx| {
        b.fx.dimmed.borrow_mut().clear();
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    assert_eq!(a11y::tree(vcx).focus(), None, "a toolbar button took focus");
    let order = a11y::tab_order(vcx, 20);
    assert_eq!(toolbar_stops(&order).len(), 1, "{order:?}");
}

/// S1: dimming a button that merely holds the stop (no focus on it) moves the stop to the next
/// enabled button.
#[gpui::test]
fn dimming_the_stop_without_focus_moves_the_stop(cx: &mut TestAppContext) {
    let rects = cx.update(HitRects::install);
    let (view, vcx) = window(cx, Scheme::Light);
    vcx.simulate_click(centre_of(&rects, "tool-select"), gpui::Modifiers::none());
    vcx.run_until_parked();
    view.update(vcx, |b, cx| {
        b.fx.dimmed.borrow_mut().push("select");
        cx.notify();
    });
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    let order = a11y::tab_order(vcx, 20);
    assert_eq!(toolbar_stops(&order), ["RadioButton:Light"], "{order:?}");
}

/// Review (2.22): dimming the appearance control while a non-first segment has focus hands focus
/// to the next toolbar entry instead of stranding it.
#[gpui::test]
fn dimming_the_control_with_a_later_segment_focused_hands_focus_on(cx: &mut TestAppContext) {
    let (view, vcx) = window(cx, Scheme::Light);
    assert_eq!(key(vcx, "tab"), "Button:Toggle sidebar");
    assert_eq!(key(vcx, "right"), "Button:Select");
    assert_eq!(key(vcx, "right"), "RadioButton:Light");
    assert_eq!(key(vcx, "right"), "RadioButton:Dark");
    view.update(vcx, |b, cx| {
        b.fx.dimmed.borrow_mut().push("theme");
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    assert_eq!(focused(vcx), "Button:Command palette");
    let order = a11y::tab_order(vcx, 20);
    assert_eq!(toolbar_stops(&order).len(), 1, "{order:?}");
}
