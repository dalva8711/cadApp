//! SELFTEST=1: in-process synthetic input. Real `NSEvent`s are created and delivered through
//! AppKit (`-[NSApplication sendEvent:]`, or `-[NSWindow sendEvent:]` when the window is not key),
//! i.e. the same path the run loop uses for hardware events. This needs no Accessibility
//! permission (unlike CGEvent posting to the HID tap) and exercises AppKit hit-testing against
//! the native `NSView` that hosts the CAMetalLayer, which is exactly what task 1.3 left open.
//! Also probes the NSAccessibility tree that VoiceOver would see.

use crate::{FIELD_NAMES, Tool, Workspace};
use gpui::{AsyncWindowContext, Bounds, Context, Pixels, WeakEntity, Window};
use gpui_component::WindowExt;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect};
use std::ffi::CStr;
use std::time::Duration;

const LEFT_DOWN: u64 = 1;
const LEFT_UP: u64 = 2;
const MOUSE_MOVED: u64 = 5;
const LEFT_DRAGGED: u64 = 6;
const KEY_DOWN: u64 = 10;
const KEY_UP: u64 = 11;
const CMD: u64 = 1 << 20;

struct Ns {
    window: Retained<AnyObject>,
    number: isize,
    content_h: f64,
}

fn ns_window() -> Option<Ns> {
    // SAFETY: AppKit getters on the main thread (GPUI's foreground executor runs on it).
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let windows: *mut AnyObject = msg_send![app, windows];
        let n: usize = msg_send![windows, count];
        for i in 0..n {
            let w: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            let visible: bool = msg_send![w, isVisible];
            if !visible {
                continue;
            }
            let cv: *mut AnyObject = msg_send![w, contentView];
            if cv.is_null() {
                continue;
            }
            let f: CGRect = msg_send![cv, frame];
            if f.size.width > 600.0 {
                let number: isize = msg_send![w, windowNumber];
                let window = Retained::retain(w)?;
                return Some(Ns { window, number, content_h: f.size.height });
            }
        }
        None
    }
}

fn uptime() -> f64 {
    // SAFETY: NSProcessInfo getters.
    unsafe {
        let pi: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        msg_send![pi, systemUptime]
    }
}

fn is_key(ns: &Ns) -> bool {
    // SAFETY: AppKit getter on a live window.
    unsafe { msg_send![&*ns.window, isKeyWindow] }
}

/// Delivers an event the way the run loop does. Must be called outside any GPUI borrow.
fn deliver(ns: &Ns, ev: &AnyObject) -> &'static str {
    // SAFETY: AppKit dispatch on the main thread; GPUI is not borrowed (we're between updates).
    unsafe {
        if is_key(ns) {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, sendEvent: ev];
            "NSApp.sendEvent"
        } else {
            let _: () = msg_send![&*ns.window, sendEvent: ev];
            "NSWindow.sendEvent"
        }
    }
}

/// `x`, `y` in GPUI window coordinates (points, top-left origin).
fn mouse(ns: &Ns, ty: u64, x: f32, y: f32) -> &'static str {
    let loc = CGPoint { x: x as f64, y: ns.content_h - y as f64 };
    let clicks: isize = if ty == MOUSE_MOVED { 0 } else { 1 };
    let pressure: f32 = if ty == LEFT_UP || ty == MOUSE_MOVED { 0.0 } else { 1.0 };
    // SAFETY: NSEvent factory with valid arguments; returns an autoreleased event we retain.
    let ev: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSEvent), mouseEventWithType: ty, location: loc, modifierFlags: 0u64,
            timestamp: uptime(), windowNumber: ns.number, context: std::ptr::null_mut::<AnyObject>(),
            eventNumber: 0isize, clickCount: clicks, pressure: pressure]
    };
    match ev {
        Some(ev) => deliver(ns, &ev),
        None => "nil-event",
    }
}

fn key(ns: &Ns, chars: &str, code: u16, mods: u64) -> &'static str {
    let mut path = "";
    for ty in [KEY_DOWN, KEY_UP] {
        let c = std::ffi::CString::new(chars).unwrap_or_default();
        // SAFETY: NSString/NSEvent factories with valid arguments.
        let ev: Option<Retained<AnyObject>> = unsafe {
            let s: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()];
            msg_send![class!(NSEvent), keyEventWithType: ty, location: CGPoint { x: 0.0, y: 0.0 },
                modifierFlags: mods, timestamp: uptime(), windowNumber: ns.number,
                context: std::ptr::null_mut::<AnyObject>(), characters: s, charactersIgnoringModifiers: s,
                isARepeat: false, keyCode: code]
        };
        if let Some(ev) = ev {
            path = deliver(ns, &ev);
        }
    }
    path
}

// ---------------- accessibility probe ----------------

fn ns_str(o: *mut AnyObject) -> Option<String> {
    if o.is_null() {
        return None;
    }
    // SAFETY: `o` is an NSString (or nil, handled above).
    unsafe {
        let is_str: bool = msg_send![o, isKindOfClass: class!(NSString)];
        if !is_str {
            return None;
        }
        let p: *const std::ffi::c_char = msg_send![o, UTF8String];
        if p.is_null() { None } else { Some(CStr::from_ptr(p).to_string_lossy().into_owned()) }
    }
}

#[derive(Default, Debug)]
pub struct A11y {
    nodes: usize,
    buttons: usize,
    labeled_buttons: Vec<String>,
    text_fields: Vec<String>,
    radio: usize,
    rows: usize,
    toolbars: usize,
}

fn walk(o: *mut AnyObject, depth: usize, out: &mut A11y) {
    if o.is_null() || depth > 40 || out.nodes > 4000 {
        return;
    }
    out.nodes += 1;
    // SAFETY: NSAccessibility protocol getters; responds-to checked first.
    unsafe {
        let responds: bool = msg_send![o, respondsToSelector: objc2::sel!(accessibilityRole)];
        if responds {
            let role: *mut AnyObject = msg_send![o, accessibilityRole];
            let label: *mut AnyObject = msg_send![o, accessibilityLabel];
            let title: *mut AnyObject = msg_send![o, accessibilityTitle];
            let role = ns_str(role).unwrap_or_default();
            let label = ns_str(label).filter(|s| !s.is_empty()).or_else(|| ns_str(title)).unwrap_or_default();
            match role.as_str() {
                "AXButton" => {
                    out.buttons += 1;
                    if !label.is_empty() {
                        out.labeled_buttons.push(label);
                    }
                }
                "AXTextField" => {
                    let v: *mut AnyObject = msg_send![o, accessibilityValue];
                    let par: *mut AnyObject = msg_send![o, accessibilityParent];
                    let pt: *mut AnyObject = if par.is_null() { par } else { msg_send![par, accessibilityTitle] };
                    let pl: *mut AnyObject = if par.is_null() { par } else { msg_send![par, accessibilityLabel] };
                    out.text_fields.push(format!(
                        "label={label:?} value={:?} parent_title={:?} parent_label={:?}",
                        ns_str(v).unwrap_or_default(), ns_str(pt).unwrap_or_default(), ns_str(pl).unwrap_or_default()
                    ))
                }
                "AXRadioButton" => out.radio += 1,
                "AXRow" | "AXOutlineRow" | "AXTreeItem" => out.rows += 1,
                "AXToolbar" => out.toolbars += 1,
                _ => {}
            }
        }
        let has_children: bool = msg_send![o, respondsToSelector: objc2::sel!(accessibilityChildren)];
        if !has_children {
            return;
        }
        let kids: *mut AnyObject = msg_send![o, accessibilityChildren];
        if kids.is_null() {
            return;
        }
        let n: usize = msg_send![kids, count];
        for i in 0..n {
            let k: *mut AnyObject = msg_send![kids, objectAtIndex: i];
            walk(k, depth + 1, out);
        }
    }
}

fn probe_a11y(ns: &Ns) -> A11y {
    let mut out = A11y::default();
    // SAFETY: AppKit getter; walk() is defensive.
    unsafe {
        let cv: *mut AnyObject = msg_send![&*ns.window, contentView];
        walk(cv, 0, &mut out);
    }
    out
}

// ---------------- the test ----------------

async fn sleep(cx: &mut AsyncWindowContext, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

fn center(b: Bounds<Pixels>) -> (f32, f32) {
    let c = b.center();
    (f32::from(c.x), f32::from(c.y))
}

pub fn start(ws: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Workspace>) {
    cx.spawn_in(window, async move |_, cx| {
        let result = run(ws, cx).await;
        match result {
            Ok(()) => {
                println!("SELFTEST PASS");
                std::process::exit(0);
            }
            Err(e) => {
                println!("SELFTEST FAIL: {e}");
                std::process::exit(1);
            }
        }
    })
    .detach();
}

async fn run(ws: WeakEntity<Workspace>, cx: &mut AsyncWindowContext) -> Result<(), String> {
    sleep(cx, 1500).await;
    let ns = ns_window().ok_or("no NSWindow found")?;
    // SAFETY: AppKit calls on the main thread.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, activateIgnoringOtherApps: true];
        let _: () = msg_send![&*ns.window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
    }
    sleep(cx, 300).await;
    println!("selftest: window #{} key={} content_h={}", ns.number, is_key(&ns), ns.content_h);

    // --- accessibility probe (what VoiceOver would see) ---
    let mut a = probe_a11y(&ns);
    if a.nodes <= 2 {
        sleep(cx, 500).await;
        a = probe_a11y(&ns);
    }
    println!(
        "A11Y nodes={} buttons={} labeled_buttons={} text_fields={} radio_buttons={} tree_rows={} toolbars={}",
        a.nodes, a.buttons, a.labeled_buttons.len(), a.text_fields.len(), a.radio, a.rows, a.toolbars
    );
    println!("A11Y labeled buttons: {:?}", a.labeled_buttons);
    println!("A11Y text fields: {:?}", a.text_fields);

    // --- 1. orbit drag over the native viewport ---
    let read = |cx: &mut AsyncWindowContext, ws: &WeakEntity<Workspace>| {
        ws.read_with(cx, |w, cx| {
            let v = w.viewport.read(cx);
            (v.yaw, v.pitch, v.stats.drag_events, v.bounds(), w.sidebar_bounds.get())
        })
        .map_err(|e| e.to_string())
    };
    let (yaw0, pitch0, drags0, vb, sb) = read(cx, &ws)?;
    if f32::from(vb.size.width) < 10.0 {
        return Err("viewport has no bounds".into());
    }
    let (x0, y0) = center(vb);
    let mut path = mouse(&ns, MOUSE_MOVED, x0, y0);
    mouse(&ns, LEFT_DOWN, x0, y0);
    sleep(cx, 16).await;
    for i in 1..=15 {
        mouse(&ns, LEFT_DRAGGED, x0 + i as f32 * 10.0, y0 + i as f32 * 3.0);
        sleep(cx, 16).await;
    }
    path = mouse(&ns, LEFT_UP, x0 + 150.0, y0 + 45.0).max(path);
    sleep(cx, 100).await;
    let (yaw1, pitch1, drags1, ..) = read(cx, &ws)?;
    println!(
        "selftest: drag via {path}: yaw {yaw0:.3}->{yaw1:.3} pitch {pitch0:.3}->{pitch1:.3} drag_events {drags0}->{drags1}"
    );
    if (yaw1 - yaw0).abs() < 0.1 || drags1 <= drags0 {
        return Err(format!("orbit drag did not reach the viewport (yaw {yaw0}->{yaw1}, drag_events {drags0}->{drags1})"));
    }

    // --- 1b. a drag over the sidebar must not orbit (no input leak) ---
    let (sx, sy) = center(sb);
    mouse(&ns, MOUSE_MOVED, sx, sy);
    mouse(&ns, LEFT_DOWN, sx, sy);
    for i in 1..=8 {
        mouse(&ns, LEFT_DRAGGED, sx + i as f32 * 8.0, sy);
        sleep(cx, 16).await;
    }
    mouse(&ns, LEFT_UP, sx + 64.0, sy);
    sleep(cx, 100).await;
    let (yaw2, ..) = read(cx, &ws)?;
    if (yaw2 - yaw1).abs() > 1e-6 {
        return Err(format!("drag over sidebar leaked into the viewport (yaw {yaw1}->{yaw2})"));
    }
    println!("selftest: sidebar drag did not orbit (yaw unchanged)");

    // --- 2. Cmd-K opens the palette ---
    let kpath = key(&ns, "k", 40, CMD);
    sleep(cx, 400).await;
    let open = cx.update(|window, cx| window.has_active_dialog(cx)).map_err(|e| e.to_string())?;
    let opens = ws.read_with(cx, |w, _| w.palette_opens).map_err(|e| e.to_string())?;
    println!("selftest: cmd-k via {kpath}: dialog_open={open} palette_opens={opens}");
    if !open || opens == 0 {
        return Err("cmd-k did not open the palette".into());
    }
    key(&ns, "\u{1b}", 53, 0);
    sleep(cx, 500).await;
    let still = cx.update(|window, cx| window.has_active_dialog(cx)).map_err(|e| e.to_string())?;
    println!("selftest: escape closed palette = {}", !still);
    if still {
        cx.update(|window, cx| window.close_dialog(cx)).map_err(|e| e.to_string())?;
        sleep(cx, 400).await;
    }
    // Return focus to the workspace (what a click on the canvas would do).
    ws.update_in(cx, |w, window, cx| gpui::Focusable::focus_handle(w, cx).focus(window, cx)).map_err(|e| e.to_string())?;
    sleep(cx, 50).await;

    // --- 3. each tool shortcut changes the active tool ---
    let mut order: Vec<Tool> = Tool::ALL.to_vec();
    order.rotate_left(1); // start with a tool that isn't active
    for t in order {
        let (ch, code) = t.key();
        key(&ns, ch, code, 0);
        sleep(cx, 60).await;
        let got = ws.read_with(cx, |w, _| w.tool).map_err(|e| e.to_string())?;
        if got != t {
            return Err(format!("shortcut '{ch}' expected {t:?}, active tool is {got:?}"));
        }
    }
    println!("selftest: all {} tool shortcuts switched the active tool", Tool::ALL.len());

    // --- 4. drag-to-scrub a numeric field ---
    let (v0, lb) = ws.read_with(cx, |w, _| (w.values[0], w.scrub_bounds[0].get())).map_err(|e| e.to_string())?;
    let (lx, ly) = center(lb);
    mouse(&ns, MOUSE_MOVED, lx, ly);
    mouse(&ns, LEFT_DOWN, lx, ly);
    sleep(cx, 16).await;
    for i in 1..=10 {
        mouse(&ns, LEFT_DRAGGED, lx + i as f32 * 10.0, ly);
        sleep(cx, 16).await;
    }
    mouse(&ns, LEFT_UP, lx + 100.0, ly);
    sleep(cx, 100).await;
    let (v1, text) = ws
        .read_with(cx, |w, cx| (w.values[0], w.field_text(0, cx)))
        .map_err(|e| e.to_string())?;
    println!("selftest: scrub '{}' {v0:.2} -> {v1:.2} (field shows \"{text}\")", FIELD_NAMES[0]);
    if (v1 - v0).abs() < 1.0 || text.trim().parse::<f64>().map(|t| (t - v1).abs() > 1e-6).unwrap_or(true) {
        return Err(format!("scrub did not change the value ({v0} -> {v1}, text {text:?})"));
    }

    let summary = ws.read_with(cx, |w, cx| w.viewport.read(cx).summary()).map_err(|e| e.to_string())?;
    println!("selftest: viewport {summary}");
    Ok(())
}
