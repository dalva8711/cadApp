//! SELFTEST of the whole shell (task 2.37), with the typical UI fixture showing. Every control is
//! found by role and name in the real `NSAccessibility` tree and used where that tree says it is:
//! by mouse, by keyboard and by accessibility action. Zero controls may be unlabeled, with the
//! palette, a context menu and a toast open too.

use super::ax::{self, Node};
use super::menus::plain_key;
use super::{
    LEFT_DOWN, LEFT_DRAGGED, LEFT_UP, MOUSE_MOVED, Ns, key, mouse, mouse_with, sleep, snap,
};
use crate::workspace::{ThemePref, Workspace};
use cad_ui::model::fixtures::Fixture;
use cad_ui::model::{RowKey, Toast, ToastKind};
use cad_ui::shell::Region;
use gpui::{AsyncWindowContext, WeakEntity};
use objc2::msg_send;

/// `NSEventModifierFlagShift`, `NSEventModifierFlagControl` and `NSEventModifierFlagCommand`.
const SHIFT: u64 = 1 << 17;
const CONTROL: u64 = 1 << 18;
const COMMAND: u64 = 1 << 20;
/// A key's characters and key code.
type Key = (&'static str, u16);
const RETURN: Key = ("\r", 36);
const SPACE: Key = (" ", 49);
/// Longer than any panel, menu or thumb animation.
const SETTLE_MS: u64 = 250;

type Ws = WeakEntity<Workspace>;

/// The roles that take input, so must have a name.
const CONTROLS: &[&str] = &[
    "AXButton",
    "AXCheckBox",
    "AXComboBox",
    "AXIncrementor",
    "AXList",
    "AXMenu",
    "AXMenuItem",
    "AXOutline",
    "AXPopUpButton",
    "AXRadioButton",
    "AXRadioGroup",
    "AXRow",
    "AXSlider",
    "AXTextArea",
    "AXTextField",
    "AXToolbar",
];

/// Fails if any control has no name.
fn all_named(nodes: &[Node], what: &str) -> Result<(), String> {
    let bad: Vec<_> = nodes
        .iter()
        .filter(|n| CONTROLS.contains(&n.role.as_str()) && n.name.trim().is_empty())
        .map(|n| format!("{} at {:?}", n.role, n.frame))
        .collect();
    let controls = nodes
        .iter()
        .filter(|n| CONTROLS.contains(&n.role.as_str()))
        .count();
    println!(
        "selftest: accessibility tree, {what}: {} elements, {controls} controls, {} unlabeled",
        nodes.len(),
        bad.len()
    );
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "unlabeled controls ({what}): {bad:?}\n{}",
            ax::dump(nodes)
        ))
    }
}

async fn click_at(ns: &Ns, cx: &mut AsyncWindowContext, at: (f32, f32), flags: u64) {
    // GPUI resolves hover from the last move, one frame later.
    mouse(ns, MOUSE_MOVED, at.0, at.1);
    sleep(cx, 80).await;
    mouse_with(ns, LEFT_DOWN, at.0, at.1, flags);
    sleep(cx, 30).await;
    mouse_with(ns, LEFT_UP, at.0, at.1, flags);
    sleep(cx, SETTLE_MS).await;
}

async fn click(
    ns: &Ns,
    cx: &mut AsyncWindowContext,
    role: &str,
    name: &str,
    flags: u64,
) -> Result<(), String> {
    let at = ax::find(&ax::tree(ns, cx).await?, role, name)?.center();
    click_at(ns, cx, at, flags).await;
    Ok(())
}

async fn press(cx: &mut AsyncWindowContext, keys: &'static str) -> Result<(), String> {
    key(cx, keys)?;
    sleep(cx, 120).await;
    Ok(())
}

/// A real key press and release (a focused control acts on the release).
async fn type_key(ns: &Ns, cx: &mut AsyncWindowContext, (text, code): Key) {
    plain_key(ns, text, code);
    sleep(cx, SETTLE_MS).await;
}

fn region(ws: &Ws, cx: &mut AsyncWindowContext) -> Result<Option<Region>, String> {
    ws.update_in(cx, |w, window, cx| w.focused_region(window, cx))
        .map_err(|e| e.to_string())
}

async fn focus(ws: &Ws, cx: &mut AsyncWindowContext, r: Region) -> Result<(), String> {
    ws.update_in(cx, |w, window, cx| w.focus_region(r, window, cx))
        .map_err(|e| e.to_string())?;
    sleep(cx, 80).await;
    Ok(())
}

fn shows(ws: &Ws, cx: &mut AsyncWindowContext, r: Region) -> Result<bool, String> {
    ws.read_with(cx, |w, _| w.region_bounds.get(r).is_some())
        .map_err(|e| e.to_string())
}

fn selection(ws: &Ws, cx: &mut AsyncWindowContext) -> Result<Vec<String>, String> {
    ws.read_with(cx, |w, cx| {
        let selection = w.app.read(cx).selection.read(cx);
        let mut keys: Vec<_> = selection
            .state()
            .items()
            .iter()
            .map(|k| k.row_key().as_str().to_owned())
            .collect();
        keys.sort();
        keys
    })
    .map_err(|e| e.to_string())
}

fn expect<T: PartialEq + std::fmt::Debug>(got: &T, want: &T, what: &str) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what}: {got:?}, want {want:?}"))
    }
}

/// Runs every check. Leaves the empty fixture, Light, and the workspace focused.
pub async fn suite(ns: &Ns, ws: &Ws, cx: &mut AsyncWindowContext) -> Result<(), String> {
    ws.update(cx, |w, cx| w.show_fixture(Fixture::Typical, cx))
        .map_err(|e| e.to_string())?;
    sleep(cx, SETTLE_MS).await;
    let nodes = ax::tree(ns, cx).await?;
    all_named(&nodes, "shell")?;
    for (role, name) in [
        ("AXToolbar", "Toolbar"),
        ("AXRadioGroup", "Appearance"),
        ("AXOutline", "Parts and features"),
        ("AXRow", "Bracket, expanded, level 2"),
        ("AXRow", "Chamfer 1, suppressed, level 3"),
        ("AXGroup", "Viewport"),
        ("AXGroup", "Inspector"),
        ("AXList", "Features"),
    ] {
        ax::find(&nodes, role, name)?;
    }
    toolbar(ns, ws, cx)
        .await
        .map_err(|e| format!("toolbar: {e}"))?;
    appearance(ns, ws, cx)
        .await
        .map_err(|e| format!("appearance switch: {e}"))?;
    sidebar(ns, ws, cx)
        .await
        .map_err(|e| format!("sidebar: {e}"))?;
    row_menu(ns, ws, cx)
        .await
        .map_err(|e| format!("row menu: {e}"))?;
    inspector(ns, ws, cx)
        .await
        .map_err(|e| format!("inspector: {e}"))?;
    toast(ns, ws, cx).await.map_err(|e| format!("toast: {e}"))?;
    // The palette's own behaviour is checked with the menus; here, only its names.
    let palette_open = |cx: &mut AsyncWindowContext| {
        ws.read_with(cx, |w, _| w.palette_open())
            .map_err(|e| e.to_string())
    };
    press(cx, "cmd-k").await?;
    sleep(cx, SETTLE_MS).await;
    expect(&palette_open(cx)?, &true, "palette open after cmd-k")?;
    all_named(&ax::tree(ns, cx).await?, "palette open")?;
    press(cx, "escape").await?;
    expect(&palette_open(cx)?, &false, "palette open after Escape")?;

    ws.update(cx, |w, cx| w.show_fixture(Fixture::Empty, cx))
        .map_err(|e| e.to_string())?;
    ws.update_in(cx, |w, window, cx| {
        w.set_theme_pref(ThemePref::Light, window, cx);
        w.focus_region(Region::Viewport, window, cx);
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, SETTLE_MS).await;
    Ok(())
}

/// Buttons work by mouse without taking the viewport's focus, and by Return and Space.
async fn toolbar(ns: &Ns, ws: &Ws, cx: &mut AsyncWindowContext) -> Result<(), String> {
    focus(ws, cx, Region::Viewport).await?;
    for (name, panel) in [
        ("Toggle sidebar", Region::Sidebar),
        ("Toggle inspector", Region::Inspector),
    ] {
        for want in [false, true] {
            click(ns, cx, "AXButton", name, 0).await?;
            expect(&shows(ws, cx, panel)?, &want, name)?;
            expect(
                &region(ws, cx)?,
                &Some(Region::Viewport),
                "focus after a click",
            )?;
        }
    }
    let zooms = |cx: &mut AsyncWindowContext| {
        ws.read_with(cx, |w, cx| w.viewport.read(cx).zoom_to_fit_count())
            .map_err(|e| e.to_string())
    };
    let before = zooms(cx)?;
    press(cx, "cmd-0").await?;
    expect(&zooms(cx)?, &(before + 1), "cmd-0 after toolbar clicks")?;
    // The last button clicked holds the toolbar's one Tab stop.
    focus(ws, cx, Region::Toolbar).await?;
    for (keys, want) in [(RETURN, false), (SPACE, true)] {
        type_key(ns, cx, keys).await;
        expect(
            &shows(ws, cx, Region::Inspector)?,
            &want,
            &format!("{keys:?}"),
        )?;
    }
    // Left goes to the palette button.
    press(cx, "left").await?;
    let nodes = ax::tree(ns, cx).await?;
    let on = nodes.iter().find(|n| n.focused).map(|n| n.name.as_str());
    expect(&on, &Some("Command palette"), "focus after Left")?;
    println!("selftest: toolbar: mouse, Return, Space and arrows ok");
    Ok(())
}

async fn appearance(ns: &Ns, ws: &Ws, cx: &mut AsyncWindowContext) -> Result<(), String> {
    focus(ws, cx, Region::Viewport).await?;
    for (name, pref) in [("Dark", ThemePref::Dark), ("Light", ThemePref::Light)] {
        click(ns, cx, "AXRadioButton", name, 0).await?;
        let got = ws
            .read_with(cx, |w, _| w.theme_pref())
            .map_err(|e| e.to_string())?;
        expect(&got, &pref, "a click on a segment")?;
        expect(&region(ws, cx)?, &Some(Region::Viewport), "focus")?;
        let nodes = ax::tree(ns, cx).await?;
        for n in nodes.iter().filter(|n| n.role == "AXRadioButton") {
            expect(
                &n.selected,
                &(n.name == name),
                &format!("{} selected", n.name),
            )?;
        }
    }
    // By keyboard: Left from the palette button reaches the selected segment, and arrows change
    // the theme at once.
    focus(ws, cx, Region::Toolbar).await?;
    for (keys, on, pref) in [
        ("left", "Light", ThemePref::Light),
        ("right", "Dark", ThemePref::Dark),
        ("right", "Command palette", ThemePref::Dark),
        ("left", "Dark", ThemePref::Dark),
        ("left", "Light", ThemePref::Light),
    ] {
        // The clicks above moved the toolbar's Tab stop to the switch itself.
        if keys == "left" && on == "Light" && pref == ThemePref::Light {
            let nodes = ax::tree(ns, cx).await?;
            if nodes.iter().any(|n| n.focused && n.name == "Light") {
                continue;
            }
        }
        press(cx, keys).await?;
        let nodes = ax::tree(ns, cx).await?;
        let focused = nodes.iter().find(|n| n.focused).map(|n| n.name.as_str());
        expect(&focused, &Some(on), &format!("focus after {keys}"))?;
        let got = ws
            .read_with(cx, |w, _| w.theme_pref())
            .map_err(|e| e.to_string())?;
        expect(&got, &pref, &format!("theme after {keys} to {on}"))?;
    }
    println!("selftest: appearance switch: mouse and arrows ok");
    Ok(())
}

async fn sidebar(ns: &Ns, ws: &Ws, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let names = |keys: &[&str]| keys.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    click(ns, cx, "AXRow", "Extrude 1, level 3", 0).await?;
    expect(&selection(ws, cx)?, &names(&["extrude-1"]), "a click")?;
    expect(
        &region(ws, cx)?,
        &Some(Region::Sidebar),
        "focus after a click",
    )?;
    click(ns, cx, "AXRow", "Hole 1, made by Claude, level 3", COMMAND).await?;
    expect(
        &selection(ws, cx)?,
        &names(&["extrude-1", "hole-1"]),
        "a command-click",
    )?;
    click(ns, cx, "AXRow", "Extrude 1, level 3", 0).await?;
    click(ns, cx, "AXRow", "Chamfer 1, suppressed, level 3", SHIFT).await?;
    expect(
        &selection(ws, cx)?,
        &names(&["chamfer-1", "extrude-1", "fillet-1"]),
        "a shift-click",
    )?;
    let nodes = ax::tree(ns, cx).await?;
    let selected = nodes
        .iter()
        .filter(|n| n.role == "AXRow" && n.selected)
        .count();
    expect(&selected, &3, "rows selected in the accessibility tree")?;
    // Keyboard: Up to the body, Left collapses it, Right expands it again.
    click(ns, cx, "AXRow", "Extrude 1, level 3", 0).await?;
    press(cx, "up").await?;
    expect(&selection(ws, cx)?, &names(&["body-1"]), "Up")?;
    for (keys, name, rows) in [
        ("left", "Bracket, collapsed, level 2", 6),
        ("right", "Bracket, expanded, level 2", 10),
    ] {
        press(cx, keys).await?;
        let nodes = ax::tree(ns, cx).await?;
        ax::find(&nodes, "AXRow", name)?;
        let shown = nodes.iter().filter(|n| n.role == "AXRow").count();
        expect(&shown, &rows, &format!("rows after {keys}"))?;
    }
    // With rows showing, an idle window still draws nothing in the viewport.
    let a = snap(cx, ws)?;
    sleep(cx, 500).await;
    expect(&snap(cx, ws)?.frames, &a.frames, "idle viewport frames")?;
    println!("selftest: sidebar: clicks with modifiers, arrows, collapse ok");
    Ok(())
}

async fn row_menu(ns: &Ns, ws: &Ws, cx: &mut AsyncWindowContext) -> Result<(), String> {
    // Control-click: `NSEvent`'s factory can't set the button number a right press needs (a true
    // right press is covered by the workspace tests).
    click(ns, cx, "AXRow", "Sketch 1, level 2", CONTROL).await?;
    expect(
        &selection(ws, cx)?,
        &vec!["sketch-1".to_owned()],
        "control-click",
    )?;
    let nodes = ax::tree(ns, cx).await?;
    all_named(&nodes, "row menu open")?;
    ax::find(&nodes, "AXMenu", "Sketch 1")?;
    ax::find(&nodes, "AXMenuItem", "Extrude")?;
    // A real click on an item closes the menu and runs it.
    let item = ax::find(&nodes, "AXMenuItem", "Hide inspector")?.center();
    click_at(ns, cx, item, 0).await;
    expect(&shows(ws, cx, Region::Inspector)?, &false, "Hide inspector")?;
    expect(&region(ws, cx)?, &Some(Region::Sidebar), "focus after")?;
    press(cx, "shift-f10").await?;
    press(cx, "end").await?;
    press(cx, "enter").await?;
    sleep(cx, SETTLE_MS).await;
    expect(&shows(ws, cx, Region::Inspector)?, &true, "Show inspector")?;
    println!("selftest: row menu: control-click, click, Shift-F10 and keys ok");
    Ok(())
}

fn distance(nodes: &[Node]) -> Result<String, String> {
    Ok(ax::find(nodes, "AXIncrementor", "Distance")?.value.clone())
}

/// Number field by accessibility action, by scrub and by Escape; the switch by click and Space.
async fn inspector(ns: &Ns, ws: &Ws, cx: &mut AsyncWindowContext) -> Result<(), String> {
    click(ns, cx, "AXRow", "Extrude 1, level 3", 0).await?;
    let nodes = ax::tree(ns, cx).await?;
    all_named(&nodes, "inspector with a feature")?;
    let field = ax::find(&nodes, "AXIncrementor", "Distance")?;
    println!(
        "selftest: Distance: value {:?}, min {:?}, max {:?}",
        field.value, field.min, field.max
    );
    expect(&field.value.as_str(), &"20 millimeters", "value")?;
    expect(&field.min.as_str(), &"0.01", "minimum")?;
    expect(&field.max.as_str(), &"1000", "maximum")?;
    // SAFETY: an accessibility action on a live element, on the main thread, with GPUI not
    // borrowed (this runs between updates).
    let _: bool = unsafe { msg_send![&*field.element, accessibilityPerformIncrement] };
    sleep(cx, SETTLE_MS).await;
    let nodes = ax::tree(ns, cx).await?;
    let up = distance(&nodes)?;
    if up == "20 millimeters" {
        return Err("accessibilityPerformIncrement did not change the value".into());
    }
    let field = ax::find(&nodes, "AXIncrementor", "Distance")?;
    // SAFETY: as above.
    let _: bool = unsafe { msg_send![&*field.element, accessibilityPerformDecrement] };
    sleep(cx, SETTLE_MS).await;
    let nodes = ax::tree(ns, cx).await?;
    expect(&distance(&nodes)?.as_str(), &"20 millimeters", "decrement")?;

    // Scrub the label: a live preview with the pointer hidden, then either a commit or Escape.
    let (x, y, _, h) = ax::find(&nodes, "AXIncrementor", "Distance")?.frame;
    let (x, y) = (x + 20.0, y + h / 2.0);
    let row = RowKey::from("extrude-1.distance");
    for escape in [true, false] {
        mouse(ns, MOUSE_MOVED, x, y);
        sleep(cx, 80).await;
        mouse(ns, LEFT_DOWN, x, y);
        for i in 1..=10u16 {
            mouse(ns, LEFT_DRAGGED, x + f32::from(i) * 4.0, y);
            sleep(cx, 10).await;
        }
        sleep(cx, 60).await;
        let live = ws
            .read_with(cx, |w, _| w.previewing() == Some(&row))
            .map_err(|e| e.to_string())?;
        expect(&live, &true, "a scrub previews the value")?;
        expect(&crate::native::pointer_hidden(), &true, "pointer hidden")?;
        if escape {
            press(cx, "escape").await?;
        }
        mouse(ns, LEFT_UP, x + 40.0, y);
        sleep(cx, SETTLE_MS).await;
        expect(&crate::native::pointer_hidden(), &false, "pointer back")?;
        let live = ws
            .read_with(cx, |w, _| w.previewing().is_some())
            .map_err(|e| e.to_string())?;
        expect(&live, &false, "the preview ended")?;
        let now = distance(&ax::tree(ns, cx).await?)?;
        println!("selftest: scrub (escape={escape}): 20 millimeters -> {now}");
        if (now == "20 millimeters") != escape {
            return Err(format!(
                "after a scrub (escape={escape}) the value is {now}"
            ));
        }
    }

    // The switch: a click, then Space on the focused switch.
    let switch = |nodes: &[Node]| {
        nodes
            .iter()
            .find(|n| n.name == "Merge with body")
            .map(|n| (n.center(), n.value.clone()))
            .ok_or_else(|| format!("no switch\n{}", ax::dump(nodes)))
    };
    let (at, on) = switch(&ax::tree(ns, cx).await?)?;
    click_at(ns, cx, at, 0).await;
    let (_, off) = switch(&ax::tree(ns, cx).await?)?;
    if on == off {
        return Err(format!("a click left the switch at {on}"));
    }
    focus(ws, cx, Region::Inspector).await?;
    for _ in 0..8 {
        press(cx, "tab").await?;
        let nodes = ax::tree(ns, cx).await?;
        if nodes
            .iter()
            .any(|n| n.focused && n.name == "Merge with body")
        {
            type_key(ns, cx, SPACE).await;
            let (_, now) = switch(&ax::tree(ns, cx).await?)?;
            expect(&now, &on, "Space on the switch")?;
            println!("selftest: inspector: actions, scrub, Escape, switch ok");
            return Ok(());
        }
    }
    Err("Tab did not reach the switch".into())
}

/// A toast is in the tree by its text, and its close button works.
async fn toast(ns: &Ns, ws: &Ws, cx: &mut AsyncWindowContext) -> Result<(), String> {
    const TEXT: &str = "Checking notifications.";
    ws.update(cx, |w, cx| {
        w.app.update(cx, |app, cx| {
            app.notify(Toast::new(ToastKind::Error, TEXT), cx);
        });
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, SETTLE_MS).await;
    let nodes = ax::tree(ns, cx).await?;
    all_named(&nodes, "toast showing")?;
    if !nodes
        .iter()
        .any(|n| n.name.contains(TEXT) || n.value.contains(TEXT))
    {
        return Err(format!("not in the tree\n{}", ax::dump(&nodes)));
    }
    let at = ax::find(&nodes, "AXButton", "Dismiss")?.center();
    click_at(ns, cx, at, 0).await;
    sleep(cx, SETTLE_MS).await;
    let left = ws
        .read_with(cx, |w, cx| w.app.read(cx).toasts().len())
        .map_err(|e| e.to_string())?;
    expect(&left, &0, "toasts after Dismiss")?;
    println!("selftest: toast: in the tree and dismissed by its button");
    Ok(())
}
