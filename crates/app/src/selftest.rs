//! `SELFTEST=1`: in-process synthetic input. Real `NSEvent`s are created and delivered through
//! `AppKit` (`-[NSApplication sendEvent:]`, or `-[NSWindow sendEvent:]` when the window is not key),
//! the same path the run loop uses for hardware events. This needs no Accessibility permission
//! (unlike posting `CGEvent`s to the HID tap) and exercises `AppKit` hit-testing against the native
//! `NSView` that hosts the `CAMetalLayer`.
//!
//! Checks: the box animates; an idle viewport renders zero frames; an orbit drag over the
//! viewport orbits; a drag over the side panel does not; theme switching re-renders; a resize
//! reaches the render thread at the right pixel size; picking hits the box; no wgpu validation
//! errors occurred.

use crate::workspace::{ThemePref, Workspace};
use cad_render::Command;
use gpui::{AsyncWindowContext, Bounds, Context, Pixels, WeakEntity, Window};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::time::Duration;

const LEFT_DOWN: u64 = 1;
const LEFT_UP: u64 = 2;
const MOUSE_MOVED: u64 = 5;
const LEFT_DRAGGED: u64 = 6;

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
        let count: usize = msg_send![windows, count];
        for i in 0..count {
            let w: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            let visible: bool = msg_send![w, isVisible];
            if !visible {
                continue;
            }
            let content: *mut AnyObject = msg_send![w, contentView];
            if content.is_null() {
                continue;
            }
            let frame: CGRect = msg_send![content, frame];
            if frame.size.width > 600.0 {
                let number: isize = msg_send![w, windowNumber];
                let window = Retained::retain(w)?;
                return Some(Ns {
                    window,
                    number,
                    content_h: frame.size.height,
                });
            }
        }
        None
    }
}

fn uptime() -> f64 {
    // SAFETY: NSProcessInfo getter.
    unsafe {
        let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        msg_send![info, systemUptime]
    }
}

fn is_key(ns: &Ns) -> bool {
    // SAFETY: AppKit getter on a live window.
    unsafe { msg_send![&*ns.window, isKeyWindow] }
}

/// Deliver an event the way the run loop does. Must be called outside any GPUI borrow.
fn deliver(ns: &Ns, event: &AnyObject) {
    // SAFETY: AppKit dispatch on the main thread; GPUI is not borrowed (we run between updates).
    unsafe {
        if is_key(ns) {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, sendEvent: event];
        } else {
            let _: () = msg_send![&*ns.window, sendEvent: event];
        }
    }
}

/// `x`, `y` in GPUI window coordinates (points, top-left origin).
fn mouse(ns: &Ns, kind: u64, x: f32, y: f32) {
    let location = CGPoint {
        x: f64::from(x),
        y: ns.content_h - f64::from(y),
    };
    let clicks: isize = isize::from(kind != MOUSE_MOVED);
    let pressure: f32 = if kind == LEFT_UP || kind == MOUSE_MOVED {
        0.0
    } else {
        1.0
    };
    // SAFETY: NSEvent factory with valid arguments; returns an autoreleased event we retain.
    let event: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSEvent), mouseEventWithType: kind, location: location, modifierFlags: 0u64,
            timestamp: uptime(), windowNumber: ns.number, context: std::ptr::null_mut::<AnyObject>(),
            eventNumber: 0isize, clickCount: clicks, pressure: pressure]
    };
    if let Some(event) = event {
        deliver(ns, &event);
    }
}

async fn sleep(cx: &mut AsyncWindowContext, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn center(b: Bounds<Pixels>) -> (f32, f32) {
    let c = b.center();
    (f32::from(c.x), f32::from(c.y))
}

/// A snapshot of the viewport's observable state.
#[derive(Clone, Copy, Debug)]
struct Snap {
    frames: u64,
    yaw: f32,
    pitch: f32,
    size_px: (u32, u32),
    drag_events: u32,
    dark: bool,
    errors: u64,
    bounds: Bounds<Pixels>,
    scale: f32,
}

fn snap(cx: &mut AsyncWindowContext, ws: &WeakEntity<Workspace>) -> Result<Snap, String> {
    ws.read_with(cx, |w, cx| {
        let v = w.viewport.read(cx);
        let h = v.handle().ok_or("no render thread")?;
        let (yaw, pitch) = h.camera_angles();
        Ok(Snap {
            frames: h.frames(),
            yaw,
            pitch,
            size_px: h.presented_size(),
            drag_events: v.drag_events(),
            dark: v.is_dark(),
            errors: h.validation_errors(),
            bounds: v.bounds(),
            scale: v.device_scale(),
        })
    })
    .map_err(|e| e.to_string())?
}

pub fn start(ws: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Workspace>) {
    cx.spawn_in(window, async move |_, cx| match run(ws, cx).await {
        Ok(()) => {
            println!("SELFTEST PASS");
            std::process::exit(0);
        }
        Err(e) => {
            println!("SELFTEST FAIL: {e}");
            std::process::exit(1);
        }
    })
    .detach();
}

fn drag(ns: &Ns, from: (f32, f32), steps: u16, step: (f32, f32)) {
    mouse(ns, MOUSE_MOVED, from.0, from.1);
    mouse(ns, LEFT_DOWN, from.0, from.1);
    for i in 1..=steps {
        let k = f32::from(i);
        mouse(ns, LEFT_DRAGGED, from.0 + k * step.0, from.1 + k * step.1);
    }
    let k = f32::from(steps);
    mouse(ns, LEFT_UP, from.0 + k * step.0, from.1 + k * step.1);
}

#[allow(clippy::too_many_lines)]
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
    println!("selftest: window #{} key={}", ns.number, is_key(&ns));

    // 1. The box auto-rotates: frames and yaw advance with no input.
    let a = snap(cx, &ws)?;
    if f32::from(a.bounds.size.width) < 10.0 {
        return Err("viewport has no bounds".into());
    }
    sleep(cx, 500).await;
    let b = snap(cx, &ws)?;
    println!(
        "selftest: auto-rotate frames {}->{} yaw {:.3}->{:.3} size_px={:?}",
        a.frames, b.frames, a.yaw, b.yaw, b.size_px
    );
    if b.frames < a.frames + 10 || (b.yaw - a.yaw).abs() < 0.05 {
        return Err("the box is not animating".into());
    }

    // 2. Idle means zero frames.
    ws.read_with(cx, |w, cx| w.viewport.read(cx).set_auto_rotate(false))
        .map_err(|e| e.to_string())?;
    sleep(cx, 300).await;
    let idle_a = snap(cx, &ws)?;
    sleep(cx, 700).await;
    let idle_b = snap(cx, &ws)?;
    println!("selftest: idle frames {}->{}", idle_a.frames, idle_b.frames);
    if idle_b.frames != idle_a.frames {
        return Err(format!(
            "idle viewport rendered {} frames",
            idle_b.frames - idle_a.frames
        ));
    }

    // 3. Orbit drag over the native viewport reaches it, and renders.
    let (x0, y0) = center(idle_b.bounds);
    drag(&ns, (x0, y0), 15, (10.0, 3.0));
    sleep(cx, 150).await;
    let after = snap(cx, &ws)?;
    println!(
        "selftest: drag yaw {:.3}->{:.3} pitch {:.3}->{:.3} drag_events {}->{} frames {}->{}",
        idle_b.yaw,
        after.yaw,
        idle_b.pitch,
        after.pitch,
        idle_b.drag_events,
        after.drag_events,
        idle_b.frames,
        after.frames
    );
    if after.drag_events <= idle_b.drag_events
        || (after.yaw - idle_b.yaw).abs() < 0.1
        || after.frames <= idle_b.frames
    {
        return Err("orbit drag did not orbit the viewport".into());
    }
    sleep(cx, 400).await;
    let settled = snap(cx, &ws)?;
    sleep(cx, 400).await;
    if snap(cx, &ws)?.frames != settled.frames {
        return Err("viewport kept rendering after the drag ended".into());
    }

    // 4. A drag over the side panel does not orbit (no input leak).
    let sidebar = ws
        .read_with(cx, |w, _| w.sidebar_bounds.get())
        .map_err(|e| e.to_string())?;
    drag(&ns, center(sidebar), 8, (8.0, 0.0));
    sleep(cx, 150).await;
    let leak = snap(cx, &ws)?;
    if (leak.yaw - settled.yaw).abs() > 1e-6 || leak.drag_events != settled.drag_events {
        return Err("a drag over the side panel leaked into the viewport".into());
    }
    println!("selftest: side-panel drag did not orbit");

    // 5. Theme switching re-renders in both directions.
    for (pref, want_dark) in [(ThemePref::Dark, true), (ThemePref::Light, false)] {
        let before = snap(cx, &ws)?;
        ws.update_in(cx, |w, window, cx| w.set_theme_pref(pref, window, cx))
            .map_err(|e| e.to_string())?;
        sleep(cx, 300).await;
        let now = snap(cx, &ws)?;
        if now.dark != want_dark || now.frames <= before.frames {
            return Err(format!(
                "theme {pref:?}: dark={} (want {want_dark}), frames {}->{}",
                now.dark, before.frames, now.frames
            ));
        }
    }
    println!("selftest: theme switch re-rendered (dark then light)");

    // 6. A resize reaches the render thread at the right pixel size.
    let before = snap(cx, &ws)?;
    // SAFETY: AppKit call on the main thread with a valid size.
    unsafe {
        let _: () = msg_send![&*ns.window, setContentSize: CGSize { width: 1100.0, height: 700.0 }];
    }
    sleep(cx, 600).await;
    let after = snap(cx, &ws)?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let want = (
        (f32::from(after.bounds.size.width) * after.scale).round() as u32,
        (f32::from(after.bounds.size.height) * after.scale).round() as u32,
    );
    println!(
        "selftest: resize presented {:?} -> {:?} (bounds say {want:?}), frames {}->{}",
        before.size_px, after.size_px, before.frames, after.frames
    );
    if after.size_px != want || after.size_px == before.size_px || after.frames <= before.frames {
        return Err("resize did not reach the render thread".into());
    }

    // 7. Picking: the ray through the viewport center hits the box.
    let (reply, hit) = std::sync::mpsc::channel();
    let (mid_x, mid_y) = (
        f32::from(u16::try_from(after.size_px.0 / 2).unwrap_or(0)),
        f32::from(u16::try_from(after.size_px.1 / 2).unwrap_or(0)),
    );
    ws.read_with(cx, |w, cx| {
        if let Some(h) = w.viewport.read(cx).handle() {
            h.send(Command::Pick {
                x: mid_x,
                y: mid_y,
                reply,
            });
        }
    })
    .map_err(|e| e.to_string())?;
    match hit.recv_timeout(Duration::from_secs(2)) {
        Ok(Some(h)) => println!(
            "selftest: pick hit triangle {} at {:.1} mm",
            h.triangle, h.distance
        ),
        other => return Err(format!("pick through the center missed the box: {other:?}")),
    }

    let end = snap(cx, &ws)?;
    if end.errors != 0 {
        return Err(format!("{} wgpu validation errors", end.errors));
    }
    println!("selftest: no wgpu validation errors");
    Ok(())
}
