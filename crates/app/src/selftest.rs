//! `SELFTEST=1`: in-process synthetic input. Real `NSEvent`s are created and delivered through
//! `AppKit` (`-[NSApplication sendEvent:]`, or `-[NSWindow sendEvent:]` when the window is not key),
//! the same path the run loop uses for hardware events. This needs no Accessibility permission
//! (unlike posting `CGEvent`s to the HID tap) and exercises `AppKit` hit-testing against the native
//! `NSView` that hosts the `CAMetalLayer`.
//!
//! Checks: the box animates; an idle viewport renders zero frames; an orbit drag over the
//! viewport orbits; a drag over the side panel does not; theme switching re-renders; a resize
//! reaches the render thread at the right pixel size; picking hits the box; no wgpu validation
//! errors occurred; the native menu bar matches the registry and its safe items work (`menus`).

mod ax;
mod menus;
mod settings;
mod shell;

pub use settings::{relaunch_config_ok, relaunch_report, relaunch_requested};

use crate::theme_follow::ThemeFollow;
use crate::workspace::{ThemePref, Workspace};
use cad_render::Command;
use cad_ui::shell::{
    INSPECTOR_COLLAPSE_BELOW_WIDTH, Layout, Panel, PanelIntent, Region,
    SIDEBAR_COLLAPSE_BELOW_WIDTH, TIMELINE_COLLAPSE_BELOW_HEIGHT,
};
use cad_ui::theme;
use cad_ui::tokens::{self, Material};
use gpui::{
    AsyncWindowContext, Bounds, Context, Focusable as _, Modifiers, PinchEvent, Pixels,
    PlatformInput, ScrollDelta, ScrollEvent, TouchPhase, WeakEntity, Window, point, px,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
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
}

impl Ns {
    /// The content view's height now (resizing and Zoom change it).
    fn content_height(&self) -> f64 {
        content_size(self).height
    }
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
                return Some(Ns { window, number });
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

/// `NSWindowOcclusionStateVisible` (bit 1). An occluded window (display asleep or
/// screen locked) gets no frames from GPUI, so every redraw-dependent step would stall.
fn is_visible(ns: &Ns) -> bool {
    // SAFETY: AppKit getter on a live window.
    let state: usize = unsafe { msg_send![&*ns.window, occlusionState] };
    state & 2 != 0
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
    mouse_with(ns, kind, x, y, 0);
}

/// [`mouse`] with `NSEventModifierFlags`.
fn mouse_with(ns: &Ns, kind: u64, x: f32, y: f32, flags: u64) {
    let location = CGPoint {
        x: f64::from(x),
        y: ns.content_height() - f64::from(y),
    };
    let clicks: isize = isize::from(kind != MOUSE_MOVED);
    let pressure: f32 = if kind == LEFT_UP || kind == MOUSE_MOVED {
        0.0
    } else {
        1.0
    };
    // SAFETY: NSEvent factory with valid arguments; returns an autoreleased event we retain.
    let event: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSEvent), mouseEventWithType: kind, location: location, modifierFlags: flags,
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
    distance: f32,
    target: [f32; 3],
    gesture_events: u32,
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
            distance: h.camera_distance(),
            target: h.camera_target(),
            gesture_events: v.gesture_events(),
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
    // The pages record where their controls are (the Settings checks click where they are).
    cad_ui::toolbar::HitRects::install(cx);
    // The suite leaves through `process::exit`. Any other quit (a stray Close Window) would end
    // the process with status 0 half way.
    // On the app, not the workspace: closing the main window drops the workspace first.
    gpui::App::on_app_quit(cx, |_| async {
        println!("SELFTEST FAIL: {}: the app quit", current_step());
        std::process::exit(1);
    })
    .detach();
    cx.spawn_in(window, async move |_, cx| {
        let mut result = run(ws.clone(), cx).await;
        // Stop the render thread and take its whole-run statistics (N6): a run that measured no
        // frames is a failure, however the steps went.
        if result.is_ok() {
            step("stats");
        }
        let stats = ws.update(cx, |w, cx| w.viewport.update(cx, |v, _| v.finish()));
        match stats {
            Ok(s) => {
                println!(
                    "selftest: stats: frames={} fps_mean={:.1} frame_ms p50={:.2} p95={:.2} max={:.2}",
                    s.frames, s.fps, s.p50_ms, s.p95_ms, s.max_ms
                );
                if result.is_ok() && (s.frames == 0 || s.p50_ms <= 0.0) {
                    result = Err("no frames were measured".into());
                }
            }
            Err(e) => result = result.and(Err(e.to_string())),
        }
        // `process::exit` skips `on_app_quit`, so save pending settings first (a relaunch with
        // the same CADAPP_CONFIG_DIR must see them).
        let _ = cx.update(|_, cx| crate::settings::app::flush_global(cx));
        match result {
            Ok(()) => {
                println!("SELFTEST PASS");
                std::process::exit(0);
            }
            Err(e) => {
                println!("SELFTEST FAIL: {}: {e}", current_step());
                std::process::exit(1);
            }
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

/// Dispatch a synthetic gesture through the window's real input path (hit test, occlusion,
/// the viewport's input layer). `NSEvent` has no public factory for scroll or magnify events,
/// so this enters at GPUI's `Window::dispatch_event`, where the platform layer's converted
/// events arrive.
fn gesture(
    cx: &mut AsyncWindowContext,
    at: (f32, f32),
    input: impl FnOnce(gpui::Point<Pixels>) -> PlatformInput,
) -> Result<(), String> {
    let event = input(point(px(at.0), px(at.1)));
    cx.update(|window, cx| {
        window.dispatch_event(event, cx);
    })
    .map_err(|e| e.to_string())
}

fn pinch_at(delta: f32) -> impl FnOnce(gpui::Point<Pixels>) -> PlatformInput {
    move |position| {
        PlatformInput::Pinch(PinchEvent {
            position,
            delta,
            modifiers: Modifiers::default(),
            phase: TouchPhase::Moved,
        })
    }
}

fn scroll_at(
    dx: f32,
    dy: f32,
    precise: bool,
    shift: bool,
) -> impl FnOnce(gpui::Point<Pixels>) -> PlatformInput {
    move |position| {
        PlatformInput::Scroll(ScrollEvent {
            position,
            delta: if precise {
                ScrollDelta::Pixels(point(px(dx), px(dy)))
            } else {
                ScrollDelta::Lines(point(dx, dy))
            },
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
            touch_phase: TouchPhase::Moved,
            ..ScrollEvent::default()
        })
    }
}

/// Smallest signed difference `a - b` between two angles in radians.
fn angle_diff(a: f32, b: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let d = (a - b).rem_euclid(tau);
    if d > tau / 2.0 { d - tau } else { d }
}

/// Poll the viewport's snapshot every 25 ms for up to 2 s until `pred` holds; returns the last
/// snapshot, or an error naming `what`.
async fn wait_until(
    cx: &mut AsyncWindowContext,
    ws: &WeakEntity<Workspace>,
    what: &str,
    pred: impl Fn(&Snap) -> bool,
) -> Result<Snap, String> {
    let mut last = snap(cx, ws)?;
    for _ in 0..80 {
        if pred(&last) {
            return Ok(last);
        }
        sleep(cx, 25).await;
        last = snap(cx, ws)?;
    }
    if pred(&last) {
        Ok(last)
    } else {
        Err(format!(
            "timed out waiting for: {what} (distance {} yaw {} pitch {} target {:?})",
            last.distance, last.yaw, last.pitch, last.target
        ))
    }
}

fn target_moved(a: &Snap, b: &Snap) -> f32 {
    (0..3)
        .map(|i| (a.target[i] - b.target[i]).powi(2))
        .sum::<f32>()
        .sqrt()
}

/// Task 2.32: pinch zooms, a wheel zooms, a two-finger scroll orbits, shift-scroll pans, and
/// non-finite deltas change nothing. Read back through the render thread's published camera.
#[allow(clippy::too_many_lines)]
async fn gesture_check(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    at: (f32, f32),
) -> Result<(), String> {
    let start = snap(cx, ws)?;

    // Pinch out (positive) zooms in, pinch in zooms out.
    for _ in 0..3 {
        gesture(cx, at, pinch_at(0.2))?;
    }
    let zin = wait_until(cx, ws, "pinch out zooms in", |s| {
        s.distance < start.distance * 0.8 && s.gesture_events >= start.gesture_events + 3
    })
    .await?;
    for _ in 0..3 {
        gesture(cx, at, pinch_at(-0.2))?;
    }
    let zout = wait_until(cx, ws, "pinch in zooms out", |s| {
        s.distance > zin.distance * 1.2
    })
    .await?;

    // Wheel (lines): up zooms in, down zooms out.
    gesture(cx, at, scroll_at(0.0, 3.0, false, false))?;
    let wup = wait_until(cx, ws, "wheel up zooms in", |s| s.distance < zout.distance).await?;
    gesture(cx, at, scroll_at(0.0, -3.0, false, false))?;
    let wdown = wait_until(cx, ws, "wheel down zooms out", |s| {
        s.distance > wup.distance
    })
    .await?;

    // Two-finger scroll orbits: fingers right lowers yaw (like a drag right); fingers vertical
    // moves pitch toward the side with room.
    gesture(cx, at, scroll_at(40.0, 0.0, true, false))?;
    let orb = wait_until(cx, ws, "two-finger scroll right lowers yaw", |s| {
        angle_diff(s.yaw, wdown.yaw) < -0.1 && (s.distance - wdown.distance).abs() < 1e-3
    })
    .await?;
    let up = if orb.pitch > 0.0 { -1.0 } else { 1.0 };
    gesture(cx, at, scroll_at(0.0, 20.0 * up, true, false))?;
    let pit = wait_until(cx, ws, "two-finger scroll changes pitch", |s| {
        (s.pitch - orb.pitch) * up > 0.05
    })
    .await?;

    // Shift-scroll pans: the target moves, the angles and distance do not.
    gesture(cx, at, scroll_at(40.0, 20.0, true, true))?;
    let pan = wait_until(cx, ws, "shift-scroll pans", |s| {
        target_moved(s, &pit) > 0.01
    })
    .await?;
    // The three target components are separate atomics (a read can mix two frames), so judge
    // yaw and distance on a settled snapshot.
    sleep(cx, 200).await;
    let pan = snap(cx, ws).unwrap_or(pan);
    if (pan.distance - pit.distance).abs() > 1e-3 || angle_diff(pan.yaw, pit.yaw).abs() > 1e-4 {
        return Err(format!(
            "shift-scroll changed angle or distance: yaw {} -> {}",
            pit.yaw, pan.yaw
        ));
    }
    println!(
        "selftest: shift-scroll pan moved {:.2} mm",
        target_moved(&pan, &pit)
    );

    // Non-finite deltas change nothing and count nothing. Let the frames settle first.
    sleep(cx, 400).await;
    let before = snap(cx, ws)?;
    gesture(cx, at, pinch_at(f32::NAN))?;
    gesture(cx, at, scroll_at(f32::NAN, f32::INFINITY, true, false))?;
    gesture(cx, at, scroll_at(f32::INFINITY, 1.0, false, true))?;
    sleep(cx, 300).await;
    let bad = snap(cx, ws)?;
    if bad.gesture_events != before.gesture_events
        || bad.frames != before.frames
        || (bad.distance - before.distance).abs() > 1e-6
        || (bad.yaw - before.yaw).abs() > 1e-6
    {
        return Err("non-finite gesture deltas were not ignored".into());
    }
    // And the viewport stays idle.
    sleep(cx, 400).await;
    if snap(cx, ws)?.frames != bad.frames {
        return Err("viewport kept rendering after the gestures ended".into());
    }
    println!(
        "selftest: gestures ok distance {:.1}->{:.1} yaw {:.3}->{:.3}",
        start.distance, wdown.distance, wdown.yaw, orb.yaw
    );
    Ok(())
}

/// A scroll and a pinch over the side panel must not reach the camera.
async fn gesture_leak_check(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    at: (f32, f32),
) -> Result<(), String> {
    sleep(cx, 300).await;
    let before = snap(cx, ws)?;
    gesture(cx, at, scroll_at(30.0, 30.0, true, false))?;
    gesture(cx, at, scroll_at(0.0, 3.0, false, false))?;
    gesture(cx, at, pinch_at(0.3))?;
    sleep(cx, 300).await;
    let after = snap(cx, ws)?;
    if after.gesture_events != before.gesture_events
        || (after.yaw - before.yaw).abs() > 1e-6
        || (after.distance - before.distance).abs() > 1e-6
    {
        return Err("a scroll or pinch over the side panel leaked into the viewport".into());
    }
    println!("selftest: side-panel scroll and pinch did not reach the camera");
    Ok(())
}

/// `SELFTEST_WINDOW=1024x674` opens the SELFTEST window at the size a CI runner gives it (its
/// 1x scale is not emulated).
/// `None` outside SELFTEST or if it isn't a size.
pub fn window_size() -> Option<(f32, f32)> {
    if std::env::var("SELFTEST").as_deref() != Ok("1") {
        return None;
    }
    let value = std::env::var("SELFTEST_WINDOW").ok()?;
    let (w, h) = value.split_once('x')?;
    let (w, h) = (w.parse::<f32>().ok()?, h.parse::<f32>().ok()?);
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
}

/// The step the suite is in; a failure names it (ADR 0010 §5).
static STEP: std::sync::Mutex<&str> = std::sync::Mutex::new("start");

fn step(name: &'static str) {
    *STEP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = name;
}

fn current_step() -> &'static str {
    *STEP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    // Another app may hold focus; retry for up to 5 s (a non-key window may not redraw).
    for _ in 0..25 {
        sleep(cx, 200).await;
        if is_key(&ns) {
            break;
        }
        // SAFETY: AppKit calls on the main thread.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
            let _: () =
                msg_send![&*ns.window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
        }
    }
    println!("selftest: window #{} key={}", ns.number, is_key(&ns));
    if !is_key(&ns) || !is_visible(&ns) {
        return Err(format!(
            "window not usable (key={}, visible={}): display asleep or locked, or another app \
             has focus; run SELFTEST under `caffeinate -u`",
            is_key(&ns),
            is_visible(&ns)
        ));
    }

    step("animation");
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

    step("idle");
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

    step("orbit drag");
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

    step("drag over a panel");
    // 4. A drag over the side panel does not orbit (no input leak).
    let sidebar = ws
        .read_with(cx, |w, _| w.region_bounds.get(Region::Sidebar))
        .map_err(|e| e.to_string())?
        .ok_or("the sidebar is not shown")?;
    drag(&ns, center(sidebar), 8, (8.0, 0.0));
    sleep(cx, 150).await;
    let leak = snap(cx, &ws)?;
    if (leak.yaw - settled.yaw).abs() > 1e-6 || leak.drag_events != settled.drag_events {
        return Err("a drag over the side panel leaked into the viewport".into());
    }
    println!("selftest: side-panel drag did not orbit");

    // 4b. Trackpad and mouse gestures (task 2.32).
    step("gestures");
    gesture_check(&ws, cx, (x0, y0)).await?;
    step("gestures over a panel");
    gesture_leak_check(&ws, cx, center(sidebar)).await?;

    step("theme switch");
    // 5. Theme switching re-renders in both directions.
    for (pref, want_dark) in [(ThemePref::Dark, true), (ThemePref::Light, false)] {
        let before = snap(cx, &ws)?;
        ws.update_in(cx, |w, window, cx| w.set_theme_pref(pref, window, cx))
            .map_err(|e| e.to_string())?;
        // Bounded wait (up to 2 s) for the re-render; a single fixed sleep was flaky.
        let mut now = snap(cx, &ws)?;
        for _ in 0..40 {
            sleep(cx, 50).await;
            now = snap(cx, &ws)?;
            if now.dark == want_dark && now.frames > before.frames {
                break;
            }
        }
        if now.dark != want_dark || now.frames <= before.frames {
            return Err(format!(
                "theme {pref:?}: dark={} (want {want_dark}), frames {}->{}",
                now.dark, before.frames, now.frames
            ));
        }
    }
    println!("selftest: theme switch re-rendered (dark then light)");

    // 5b. Window material (task 2.11): blur view when translucent, opaque fallback when Reduce
    // Transparency is forced, and the viewport keeps rendering through both switches.
    step("window material");
    material_check(&ns, &ws, cx).await?;

    // 5b2. Live theme switch and Reduce Motion (task 2.19).
    step("live theme switch");
    live_theme_check(&ws, cx).await?;
    step("reduce motion");
    reduce_motion_check(&ws, cx).await?;

    // 5c. Window shell (task 2.18): title, panel toggles, F6 and cmd-0 through the real keymap.
    step("window shell");
    shell_check(&ws, cx).await?;

    // 5d. Native menu bar (task 2.31): walk NSApp.mainMenu, perform the safe items, and drive
    // Cut, Copy, Paste and Select all in a real text field.
    step("menu bar");
    menus::menu_check(&ns, &ws, cx).await?;

    // 5e. The shell with a fixture: the native accessibility tree, and every control by mouse,
    // keyboard and accessibility action (task 2.37).
    step("shell suite");
    shell::suite(&ns, &ws, cx).await?;

    step("resize");
    set_panels(&ws, cx, PanelIntent::Auto)?;
    sleep(cx, 250).await;
    // 6. A resize reaches the render thread at the right pixel size.
    let before = snap(cx, &ws)?;
    // SAFETY: AppKit call on the main thread with a valid size.
    unsafe {
        let _: () = msg_send![&*ns.window, setContentSize: CGSize { width: 1100.0, height: 700.0 }];
    }
    sleep(cx, 600).await;
    let got = content_size(&ns);
    if (got.width - 1100.0).abs() > 1.0 || (got.height - 700.0).abs() > 1.0 {
        return Err(format!("asked for a 1100x700 window, got {got:?}"));
    }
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

    // 6b. Live resize (task 2.10, N3): 30 `setFrame` steps; at each, the drawable must reach
    // view bounds x scale within 2 frames, and no frame may be presented at a stale size.
    step("live resize");
    resize_sweep(&ns, &ws, cx).await?;

    // 6c. A backing-scale change updates contentsScale and the drawable (N3).
    step("scale change");
    scale_change(&ws, cx).await?;

    step("picking");
    // 7. Picking: the ray through the viewport center hits the box.
    let (reply, hit) = std::sync::mpsc::channel();
    // The sweep changed the size, so take the viewport as it is now.
    let now = snap(cx, &ws)?;
    let (mid_x, mid_y) = (
        f32::from(u16::try_from(now.size_px.0 / 2).unwrap_or(0)),
        f32::from(u16::try_from(now.size_px.1 / 2).unwrap_or(0)),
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

/// One sample of everything that has to agree during a resize.
#[derive(Clone, Copy)]
struct ResizeSample {
    frames: u64,
    presented: (u32, u32),
    layer_px: (u32, u32),
    drawable: (u32, u32),
}

fn resize_sample(
    cx: &mut AsyncWindowContext,
    ws: &WeakEntity<Workspace>,
) -> Result<ResizeSample, String> {
    ws.read_with(cx, |w, cx| {
        let v = w.viewport.read(cx);
        let h = v.handle().ok_or("no render thread")?;
        Ok(ResizeSample {
            frames: h.frames(),
            presented: h.presented_size(),
            layer_px: v.layer_pixel_size().ok_or("no layer")?,
            drawable: v.layer_drawable_size().ok_or("no layer")?,
        })
    })
    .map_err(|e| e.to_string())?
}

fn window_frame(ns: &Ns) -> CGRect {
    // SAFETY: AppKit getter on a live window, main thread.
    unsafe { msg_send![&*ns.window, frame] }
}

fn content_size(ns: &Ns) -> CGSize {
    // SAFETY: AppKit getters on a live window, main thread.
    unsafe {
        let content: *mut AnyObject = msg_send![&*ns.window, contentView];
        let frame: CGRect = msg_send![content, frame];
        frame.size
    }
}

const FRAME_MS: f64 = 1000.0 / 60.0;
const MAX_LAG_FRAMES: f64 = 2.0;

#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
async fn resize_sweep(
    ns: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let start = window_frame(ns);
    let snap0 = snap(cx, ws)?;
    let dpr = f64::from(snap0.scale);
    let mut worst_ms = 0.0f64;
    // Sampled check (presented vs layer pixel size when a new frame was seen). Strict in the
    // step-wait pass once a step has settled; informational in the burst pass, where one frame
    // per `setFrame` can be in flight (the documented residual).
    let mut settled_bad = 0u32;
    let mut burst_bad = 0u32;
    let mut mismatches = 0u32;
    let presented_before = stale_presented(ws, cx)?;
    // The sweep has to cross both collapse rules, or it proves less than it says.
    let mut inspector_seen = [false; 2];
    let mut timeline_seen = [false; 2];
    for pass in ["step-wait", "burst"] {
        let burst = pass == "burst";
        let mut prev: Option<ResizeSample> = None;
        let mut pass_worst = 0.0f64;
        for i in 1..=30u32 {
            let k = f64::from(i);
            // Sweep width 1000..1300 and height 640..790, going up and down so both directions run.
            let tri = if i <= 15 { k } else { 30.0 - k };
            let frame = CGRect {
                origin: start.origin,
                size: CGSize {
                    width: 1000.0 + tri * 20.0,
                    height: 640.0 + tri * 10.0,
                },
            };
            // SAFETY: AppKit call on the main thread with a valid frame.
            unsafe {
                let _: () = msg_send![&*ns.window, setFrame: frame, display: true, animate: false];
            }
            let layout = expected_layout(ns, ws, cx)?;
            inspector_seen[usize::from(layout.is_open(Panel::Inspector))] = true;
            timeline_seen[usize::from(layout.is_open(Panel::Timeline))] = true;
            let target = expected_viewport_px(ns, ws, cx, dpr)?;
            let began = std::time::Instant::now();
            let budget = if burst { 8.0 } else { 150.0 };
            let mut converged_ms = None;
            loop {
                let s = resize_sample(cx, ws)?;
                let bad = prev.is_some_and(|p| s.frames > p.frames) && s.presented != s.layer_px;
                if bad {
                    println!(
                        "selftest:   bad sample ({pass}, step {i}): frames {} presented {:?} layer_px {:?} drawable {:?} target {target:?}",
                        s.frames, s.presented, s.layer_px, s.drawable
                    );
                    if burst {
                        burst_bad += 1;
                    }
                }
                prev = Some(s);
                if s.drawable == target && s.presented == target && s.layer_px == target {
                    converged_ms = Some(began.elapsed().as_secs_f64() * 1000.0);
                    if !burst {
                        break;
                    }
                }
                if began.elapsed().as_secs_f64() * 1000.0 >= budget {
                    break;
                }
                sleep(cx, 2).await;
            }
            if !burst {
                // Settled: for the next 20 ms no newly seen frame may differ from the layer.
                for _ in 0..10 {
                    sleep(cx, 2).await;
                    let s = resize_sample(cx, ws)?;
                    if prev.is_some_and(|p| s.frames > p.frames) && s.presented != s.layer_px {
                        settled_bad += 1;
                        println!(
                            "selftest:   bad settled sample (step {i}): frames {} presented {:?} layer_px {:?} drawable {:?}",
                            s.frames, s.presented, s.layer_px, s.drawable
                        );
                    }
                    prev = Some(s);
                }
                let ms = converged_ms.unwrap_or(f64::INFINITY);
                pass_worst = pass_worst.max(ms);
                if ms > MAX_LAG_FRAMES * FRAME_MS {
                    mismatches += 1;
                    println!(
                        "selftest:   step {i}: target {target:?} reached after {ms:.1} ms ({:.1} frames)",
                        ms / FRAME_MS
                    );
                }
            }
        }
        // After the last step, the final size must settle within 2 frames.
        let target = expected_viewport_px(ns, ws, cx, dpr)?;
        let began = std::time::Instant::now();
        let mut settled = None;
        while began.elapsed().as_millis() < 150 {
            let s = resize_sample(cx, ws)?;
            if s.drawable == target && s.presented == target && s.layer_px == target {
                settled = Some(began.elapsed().as_secs_f64() * 1000.0);
                break;
            }
            sleep(cx, 2).await;
        }
        let settle_ms = settled.unwrap_or(f64::INFINITY);
        let step_lag = if burst {
            "n/a (steps are 8 ms apart)".to_string()
        } else {
            format!("{pass_worst:.1} ms")
        };
        println!(
            "selftest: resize sweep ({pass}): worst step lag {step_lag}, final settle {settle_ms:.1} ms ({:.1} frames)",
            settle_ms / FRAME_MS
        );
        worst_ms = worst_ms.max(pass_worst).max(settle_ms);
        if settle_ms > MAX_LAG_FRAMES * FRAME_MS {
            mismatches += 1;
        }
    }
    let dropped = ws
        .read_with(cx, |w, cx| {
            w.viewport
                .read(cx)
                .handle()
                .map_or(0, cad_render::ViewportHandle::stale_frames_dropped)
        })
        .map_err(|e| e.to_string())?;
    let presented_stale = stale_presented(ws, cx)? - presented_before;
    println!(
        "selftest: resize sweep: worst lag {worst_ms:.1} ms ({:.1} frames); renderer: frames presented at a stale size {presented_stale}, dropped and redrawn {dropped}; sampled: bad after settling {settled_bad}, bad during burst {burst_bad} (allowed 30); steps over 2 frames {mismatches}",
        worst_ms / FRAME_MS
    );
    if inspector_seen != [true; 2] || timeline_seen != [true; 2] {
        return Err(format!(
            "the sweep did not cross the collapse rules (closed, open): inspector {inspector_seen:?}, timeline {timeline_seen:?}"
        ));
    }
    if mismatches > 0 {
        return Err(format!(
            "drawable lagged view bounds x scale by more than 2 frames on {mismatches} steps"
        ));
    }
    if presented_stale > 0 {
        return Err(format!(
            "the renderer presented {presented_stale} frames at a stale size"
        ));
    }
    if settled_bad > 0 {
        return Err(format!(
            "{settled_bad} frames differed from the layer size after a step had settled"
        ));
    }
    if burst_bad > 30 {
        return Err(format!(
            "{burst_bad} sampled frames differed from the layer size in the burst (allowed 30, one per step)"
        ));
    }
    Ok(())
}

/// The shell layout for the window's current content size.
fn expected_layout(
    ns: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<Layout, String> {
    let c = content_size(ns);
    #[allow(clippy::cast_possible_truncation)]
    ws.read_with(cx, |w, cx| {
        w.layout_for((c.width as f32, c.height as f32), cx)
    })
    .map_err(|e| e.to_string())
}

/// The viewport's device-pixel size the shell layout predicts for the window's current content
/// size (the collapse rules change the panels as the sweep crosses 1100 pt wide and 700 pt tall).
fn expected_viewport_px(
    ns: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    dpr: f64,
) -> Result<(u32, u32), String> {
    let (_, _, w, h) = expected_layout(ns, ws, cx)?.viewport_rect();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok((
        (f64::from(w) * dpr).round().max(0.0) as u32,
        (f64::from(h) * dpr).round().max(0.0) as u32,
    ))
}

fn stale_presented(ws: &WeakEntity<Workspace>, cx: &mut AsyncWindowContext) -> Result<u64, String> {
    ws.read_with(cx, |w, cx| {
        w.viewport
            .read(cx)
            .handle()
            .map_or(0, cad_render::ViewportHandle::stale_frames_presented)
    })
    .map_err(|e| e.to_string())
}

async fn scale_change(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let (orig, hook) = (snap(cx, ws)?.scale, 1.0f32);
    let hook = if (orig - hook).abs() < 0.01 {
        2.0
    } else {
        hook
    };
    // First force `hook`, then clear the override (`None`) and expect the real scale back.
    for (over, want) in [(Some(hook), hook), (None, orig)] {
        ws.update(cx, |w, cx| {
            w.viewport
                .update(cx, |v, cx| v.debug_override_scale(over, cx));
        })
        .map_err(|e| e.to_string())?;
        sleep(cx, 400).await;
        let (cs, s) = ws
            .read_with(cx, |w, cx| {
                let v = w.viewport.read(cx);
                (v.layer_contents_scale(), v.layer_pixel_size())
            })
            .map_err(|e| e.to_string())?;
        let now = snap(cx, ws)?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let want_px = (
            (f32::from(now.bounds.size.width) * want).round() as u32,
            (f32::from(now.bounds.size.height) * want).round() as u32,
        );
        println!(
            "selftest: scale hook {want}: contentsScale={cs:?} layer_px={s:?} presented={:?} want {want_px:?}",
            now.size_px
        );
        let ok_scale = cs.is_some_and(|c| (c - f64::from(want)).abs() < 1e-6)
            && (now.scale - want).abs() < 1e-6;
        if !ok_scale || now.size_px != want_px || s != Some(want_px) {
            return Err(format!("backing-scale change to {want} was not applied"));
        }
    }
    Ok(())
}

/// Number of `NSVisualEffectView`s in the window's view tree (the blur backdrop GPUI installs for
/// `WindowBackgroundAppearance::Blurred`), searched from the content view's superview down.
fn visual_effect_view_count(ns: &Ns) -> usize {
    fn walk(view: *mut AnyObject, class: &AnyClass) -> usize {
        if view.is_null() {
            return 0;
        }
        // SAFETY: AppKit getters on live views, main thread; `subviews` is an NSArray of NSView.
        unsafe {
            let is: bool = msg_send![view, isKindOfClass: class];
            let subs: *mut AnyObject = msg_send![view, subviews];
            let n: usize = msg_send![subs, count];
            let mut total = usize::from(is);
            for i in 0..n {
                let child: *mut AnyObject = msg_send![subs, objectAtIndex: i];
                total += walk(child, class);
            }
            total
        }
    }
    // SAFETY: AppKit getters on a live window, main thread.
    unsafe {
        let content: *mut AnyObject = msg_send![&*ns.window, contentView];
        let root: *mut AnyObject = if content.is_null() {
            content
        } else {
            let sup: *mut AnyObject = msg_send![content, superview];
            if sup.is_null() { content } else { sup }
        };
        walk(root, class!(NSVisualEffectView))
    }
}

fn window_is_opaque(ns: &Ns) -> bool {
    // SAFETY: AppKit getter on a live window, main thread.
    unsafe { msg_send![&*ns.window, isOpaque] }
}

async fn material_check(
    ns: &Ns,
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    // (hook value, expected material, expects a blur view, expects an opaque window)
    for (forced, want, blur, opaque) in [
        (Some(true), Material::Opaque, false, true),
        (Some(false), Material::Translucent, true, false),
        (Some(true), Material::Opaque, false, true),
        // Back to following the OS: translucent unless Reduce Transparency is really on.
        (None, Material::Translucent, true, false),
    ] {
        ws.update_in(cx, |w, window, cx| {
            w.force_reduce_transparency(forced, window, cx);
        })
        .map_err(|e| e.to_string())?;
        sleep(cx, 250).await;
        let got = ws
            .read_with(cx, |w, _| w.material())
            .map_err(|e| e.to_string())?;
        let os_reduce = crate::native::reduce_transparency_enabled();
        let (want, blur, opaque) = if forced.is_none() && os_reduce {
            (Material::Opaque, false, true)
        } else {
            (want, blur, opaque)
        };
        // The theme mapping: no opaque fill behind translucent regions.
        let (dark, bg) = ws
            .update(cx, |w, cx| (w.is_dark(), theme::window_background(cx)))
            .map_err(|e| e.to_string())?;
        let opaque_tokens = theme::colors(dark, Material::Opaque);
        let tr_tokens = theme::colors(dark, Material::Translucent);
        let theme_ok = if opaque {
            let w = opaque_tokens.surface_window;
            let close = |x: f32, y: f32| (x - y).abs() < 1e-4;
            close(bg.h, w.h)
                && close(bg.s, w.s)
                && close(bg.l, w.l)
                && close(bg.a, w.a)
                && opaque_tokens.surface_sidebar.a >= 1.0
        } else {
            bg.a < 0.01 && tr_tokens.surface_sidebar.a < 1.0
        };
        if !theme_ok {
            return Err(format!(
                "material {want:?}: theme background alpha {:.3} / sidebar alpha do not match the material",
                bg.a
            ));
        }
        let vev = visual_effect_view_count(ns);
        let win_opaque = window_is_opaque(ns);
        println!(
            "selftest: material hook {forced:?}: {got:?} NSVisualEffectView={vev} window.isOpaque={win_opaque} (os reduce={os_reduce})"
        );
        if got != want || (vev > 0) != blur || win_opaque != opaque {
            return Err(format!(
                "material hook {forced:?}: want {want:?} blur={blur} opaque={opaque}, got {got:?} blur views={vev} opaque={win_opaque}"
            ));
        }
        // The CAMetalLayer viewport must keep rendering after the window background switch.
        let a = snap(cx, ws)?;
        ws.read_with(cx, |w, cx| w.viewport.read(cx).set_auto_rotate(true))
            .map_err(|e| e.to_string())?;
        // Bounded wait (up to 2 s) for the frames to advance, as in the theme step.
        let mut b = snap(cx, ws)?;
        for _ in 0..40 {
            sleep(cx, 50).await;
            b = snap(cx, ws)?;
            if b.frames >= a.frames + 5 {
                break;
            }
        }
        ws.read_with(cx, |w, cx| w.viewport.read(cx).set_auto_rotate(false))
            .map_err(|e| e.to_string())?;
        sleep(cx, 150).await;
        if b.frames < a.frames + 5 {
            return Err(format!(
                "viewport stopped rendering after material {want:?}"
            ));
        }
    }
    // The OS notification path: posting the notification re-evaluates the material.
    let before = ws
        .read_with(cx, |w, _| w.material_refreshes())
        .map_err(|e| e.to_string())?;
    crate::native::post_display_options_changed();
    sleep(cx, 250).await;
    let after = ws
        .read_with(cx, |w, _| w.material_refreshes())
        .map_err(|e| e.to_string())?;
    if after <= before {
        return Err("Reduce Transparency notification did not reach the workspace".into());
    }
    println!("selftest: material switch: blur view when translucent, opaque fallback when forced");
    Ok(())
}

/// How long the renderer may take to present the new clear color once the shell has switched:
/// one `Fifo` vsync (about 17 ms at 60 Hz) plus this loop's 5 ms poll and scheduling slack.
/// The shell tokens and the `NativeView` background are set synchronously inside the appearance
/// callback, so they carry no time budget of their own (only a 1 s sanity timeout).
const RENDER_CLEAR_BUDGET_MS: u128 = 100;

/// What the themed surfaces currently show, read back after a theme switch.
#[allow(clippy::struct_excessive_bools)] // independent readouts
struct ThemeReadout {
    shell_dark: bool,
    shell_tokens_ok: bool,
    viewport_dark: bool,
    native_background_ok: bool,
    /// The renderer's last presented clear color and dark flag matched the token.
    presented_ok: bool,
    presented: Option<([u8; 3], bool)>,
}

impl ThemeReadout {
    /// Shell tokens and `NativeView` background (main-thread state, no time budget).
    fn shell_switched(&self, dark: bool) -> bool {
        self.shell_dark == dark
            && self.shell_tokens_ok
            && self.viewport_dark == dark
            && self.native_background_ok
    }
}

/// Whether two GPUI colors are equal within float noise (never `==` on floats).
fn hsla_close(a: gpui::Hsla, b: gpui::Hsla) -> bool {
    let close = |x: f32, y: f32| (x - y).abs() < 1e-4;
    close(a.h, b.h) && close(a.s, b.s) && close(a.l, b.l) && close(a.a, b.a)
}

fn theme_readout(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    want_dark: bool,
) -> Result<ThemeReadout, String> {
    ws.read_with(cx, |w, cx| {
        let v = w.viewport.read(cx);
        let want = ThemeFollow::for_dark(want_dark, w.material());
        let presented = v
            .handle()
            .and_then(cad_render::ViewportHandle::presented_theme);
        ThemeReadout {
            shell_dark: w.is_dark(),
            shell_tokens_ok: hsla_close(theme::applied_text_primary(cx), want.colors.text_primary),
            viewport_dark: v.is_dark(),
            native_background_ok: v
                .applied_background()
                .is_some_and(|b| hsla_close(b, want.viewport.background)),
            presented_ok: presented == Some((want.viewport.render.clear, want_dark)),
            presented,
        }
    })
    .map_err(|e| e.to_string())
}

/// Overrides `NSApp.appearance` (as flipping the system appearance would) and asserts that the
/// shell tokens and the `NativeView` background follow, then that the renderer presents the new
/// clear color within [`RENDER_CLEAR_BUDGET_MS`], in both directions.
async fn live_theme_check(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    ws.update_in(cx, |w, window, cx| {
        w.set_theme_pref(ThemePref::System, window, cx);
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, 250).await;
    for want_dark in [true, false, true, false] {
        let started = std::time::Instant::now();
        crate::native::set_app_appearance(Some(want_dark));
        let mut readout = theme_readout(ws, cx, want_dark)?;
        while !readout.shell_switched(want_dark) && started.elapsed() < Duration::from_secs(1) {
            sleep(cx, 5).await;
            readout = theme_readout(ws, cx, want_dark)?;
        }
        let shell_ms = started.elapsed().as_millis();
        if !readout.shell_switched(want_dark) {
            crate::native::set_app_appearance(None);
            return Err(format!(
                "live theme switch to dark={want_dark}: shell={} tokens={} viewport={} background={} after 1 s",
                readout.shell_dark,
                readout.shell_tokens_ok,
                readout.viewport_dark,
                readout.native_background_ok
            ));
        }
        // The renderer's budget starts when the shell has switched (when it was told).
        let render_started = std::time::Instant::now();
        while !readout.presented_ok && render_started.elapsed() < Duration::from_secs(1) {
            sleep(cx, 5).await;
            readout = theme_readout(ws, cx, want_dark)?;
        }
        let render_ms = render_started.elapsed().as_millis();
        println!(
            "selftest: NSApp.appearance dark={want_dark}: shell+background after {shell_ms} ms, clear={:?} after a further {render_ms} ms",
            readout.presented
        );
        if !readout.presented_ok || render_ms > RENDER_CLEAR_BUDGET_MS {
            crate::native::set_app_appearance(None);
            return Err(format!(
                "live theme switch to dark={want_dark}: renderer clear color {:?} after {render_ms} ms (budget {RENDER_CLEAR_BUDGET_MS} ms)",
                readout.presented
            ));
        }
    }
    crate::native::set_app_appearance(None);
    ws.update_in(cx, |w, window, cx| {
        w.set_theme_pref(ThemePref::Light, window, cx);
    })
    .map_err(|e| e.to_string())?;
    println!(
        "selftest: live theme switch: shell tokens and NativeView background follow; clear color within {RENDER_CLEAR_BUDGET_MS} ms"
    );
    Ok(())
}

fn orbit_state(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(u64, u64, f32), String> {
    ws.read_with(cx, |w, cx| {
        let h = w.viewport.read(cx).handle().ok_or("no render thread")?;
        Ok((h.frames(), h.orbit_frames(), h.camera_angles().0))
    })
    .map_err(|e| e.to_string())?
}

/// Forces Reduce Motion on: the auto-orbit must render 0 orbit frames and animation durations
/// are 0; forced off, the orbit runs and durations return.
async fn reduce_motion_check(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    use cad_ui::motion::MotionExt as _;
    // Reduce Motion first, then ask for the orbit: with no drain, any orbit frame shows up.
    ws.update_in(cx, |w, window, cx| {
        w.force_reduce_motion(Some(true), window, cx);
    })
    .map_err(|e| e.to_string())?;
    let (frames_a, orbit_a, yaw_a) = orbit_state(ws, cx)?;
    ws.read_with(cx, |w, cx| w.viewport.read(cx).set_auto_rotate(true))
        .map_err(|e| e.to_string())?;
    sleep(cx, 600).await;
    let (frames_b, orbit_b, yaw_b) = orbit_state(ws, cx)?;
    let (on, fast_on) = ws
        .read_with(cx, |w, cx| {
            // The viewport (and through it the render thread) was told too.
            (
                cx.reduce_motion() && w.viewport.read(cx).reduce_motion(),
                cx.motion_fast(),
            )
        })
        .map_err(|e| e.to_string())?;
    println!(
        "selftest: reduce motion on: orbit frames {orbit_a}->{orbit_b}, frames {frames_a}->{frames_b}, yaw {yaw_a:.3}->{yaw_b:.3}, motion.fast={fast_on:?}"
    );
    if !on || !fast_on.is_zero() {
        return Err("Reduce Motion did not make animations instant".into());
    }
    // The redraw for the commands may present a frame or two; the orbit must not advance.
    if orbit_b != orbit_a || frames_b > frames_a + 3 || (yaw_b - yaw_a).abs() > 1e-6 {
        return Err(format!(
            "auto-orbit ran under Reduce Motion: orbit frames {orbit_a}->{orbit_b}, frames {frames_a}->{frames_b}"
        ));
    }
    ws.update_in(cx, |w, window, cx| {
        w.force_reduce_motion(Some(false), window, cx);
    })
    .map_err(|e| e.to_string())?;
    let mut now = orbit_state(ws, cx)?;
    for _ in 0..40 {
        sleep(cx, 50).await;
        now = orbit_state(ws, cx)?;
        if now.1 >= orbit_b + 5 {
            break;
        }
    }
    let fast_off = ws
        .read_with(cx, |_, cx| cx.motion_fast())
        .map_err(|e| e.to_string())?;
    if now.1 < orbit_b + 5 || fast_off != Duration::from_millis(u64::from(tokens::MOTION_FAST_MS)) {
        return Err(format!(
            "auto-orbit did not resume with Reduce Motion off: orbit frames {}->{}, motion.fast={fast_off:?}",
            orbit_b, now.1
        ));
    }
    ws.read_with(cx, |w, cx| w.viewport.read(cx).set_auto_rotate(false))
        .map_err(|e| e.to_string())?;
    // Back to following the OS, then prove the notification path re-reads the setting.
    ws.update_in(cx, |w, window, cx| {
        w.force_reduce_motion(None, window, cx);
    })
    .map_err(|e| e.to_string())?;
    let refreshes_before = ws
        .read_with(cx, |w, _| w.material_refreshes())
        .map_err(|e| e.to_string())?;
    crate::native::post_display_options_changed();
    sleep(cx, 250).await;
    let refreshes_after = ws
        .read_with(cx, |w, _| w.material_refreshes())
        .map_err(|e| e.to_string())?;
    if refreshes_after <= refreshes_before {
        return Err("the display-options notification did not re-read Reduce Motion".into());
    }
    let (flag, os) = ws
        .read_with(cx, |_, cx| {
            (cx.reduce_motion(), crate::native::reduce_motion_enabled())
        })
        .map_err(|e| e.to_string())?;
    if flag != os {
        return Err(format!(
            "Reduce Motion flag {flag} does not follow the OS ({os})"
        ));
    }
    println!("selftest: reduce motion: orbit frames 0 while on, resumes when off, follows the OS");
    Ok(())
}

/// Synthesizes a keystroke through the real keymap and key-context dispatch.
fn key(cx: &mut AsyncWindowContext, keys: &'static str) -> Result<bool, String> {
    let keystroke = gpui::Keystroke::parse(keys).map_err(|e| format!("{keys}: {e}"))?;
    // Not through the workspace entity: the handlers the keystroke reaches update it.
    cx.update(|window, cx| window.dispatch_keystroke(keystroke, cx))
        .map_err(|e| e.to_string())
}

/// Gives all three panels the same intent. The steps from the window shell to the shell suite run
/// with every panel open; the resize steps check the collapse rules, so they need `Auto`.
fn set_panels(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    intent: PanelIntent,
) -> Result<(), String> {
    ws.update(cx, |w, cx| {
        w.app.update(cx, |a, cx| {
            for p in [Panel::Sidebar, Panel::Inspector, Panel::Timeline] {
                a.panels.set_intent(p, intent);
            }
            cx.notify();
        });
    })
    .map_err(|e| e.to_string())
}

#[allow(clippy::too_many_lines)]
async fn shell_check(
    ws: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let region = |cx: &mut AsyncWindowContext| {
        ws.update_in(cx, |w, window, cx| w.focused_region(window, cx))
            .map_err(|e| e.to_string())
    };
    // Title bound to AppState.
    let title = ws
        .read_with(cx, |w, cx| w.app.read(cx).document_name().to_owned())
        .map_err(|e| e.to_string())?;
    if title != "Untitled" {
        return Err(format!("title is {title:?}, want \"Untitled\""));
    }
    let shown = |cx: &mut AsyncWindowContext, r: Region| {
        ws.read_with(cx, |w, _| w.region_bounds.get(r).is_some())
            .map_err(|e| e.to_string())
    };
    // A small display (a CI runner's is 1024 pt wide) hides panels by the shell's own rule. Check
    // that what is painted follows it, then open the hidden ones as a user would.
    for (panel, r) in [
        (Panel::Sidebar, Region::Sidebar),
        (Panel::Inspector, Region::Inspector),
        (Panel::Timeline, Region::Timeline),
    ] {
        let (open, (width, height)) = ws
            .update_in(cx, |w, window, cx| {
                let layout = w.layout(window, cx);
                (layout.is_open(panel), layout.window)
            })
            .map_err(|e| e.to_string())?;
        // The collapsed timeline keeps its header on screen.
        if shown(cx, r)? != (open || panel == Panel::Timeline) {
            return Err(format!(
                "{r:?}: open={open}, but the window paints otherwise"
            ));
        }
        let fits = match panel {
            Panel::Sidebar => width >= SIDEBAR_COLLAPSE_BELOW_WIDTH,
            Panel::Inspector => width >= INSPECTOR_COLLAPSE_BELOW_WIDTH,
            Panel::Timeline => height >= TIMELINE_COLLAPSE_BELOW_HEIGHT,
        };
        if open != fits {
            return Err(format!(
                "{r:?} starts with open={open} in a {width}x{height} pt window, want {fits}"
            ));
        }
        if !open {
            println!(
                "selftest: the {width}x{height} pt window starts with the {r:?} hidden; opening it"
            );
            ws.update_in(cx, |w, window, cx| w.toggle_panel(panel, window, cx))
                .map_err(|e| e.to_string())?;
            sleep(cx, 250).await;
        }
    }
    for r in Region::ORDER {
        if !shown(cx, r)? {
            return Err(format!("{r:?} is not painted with every panel open"));
        }
    }
    // Panel toggles: ctrl-cmd-s (sidebar), cmd-alt-i (inspector), and the timeline action.
    for (keys, r) in [
        ("ctrl-cmd-s", Region::Sidebar),
        ("cmd-alt-i", Region::Inspector),
    ] {
        let handled = key(cx, keys)?;
        sleep(cx, 250).await;
        if !handled {
            return Err(format!("{keys} was not handled"));
        }
        if shown(cx, r)? {
            return Err(format!("{keys} did not hide the {r:?}"));
        }
        let a = snap(cx, ws)?;
        key(cx, keys)?;
        sleep(cx, 250).await;
        if !shown(cx, r)? {
            return Err(format!("{keys} did not show the {r:?} again"));
        }
        let b = snap(cx, ws)?;
        println!(
            "selftest: {keys} toggled the {r:?} (viewport {:?} -> {:?})",
            a.size_px, b.size_px
        );
    }
    let tl = |cx: &mut AsyncWindowContext| {
        ws.read_with(cx, |w, _| w.region_bounds.get(Region::Timeline))
            .map_err(|e| e.to_string())
    };
    let before = tl(cx)?.map(|b| f32::from(b.size.height));
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(crate::commands::registry::ToggleTimeline), cx);
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, 250).await;
    let after = tl(cx)?.map(|b| f32::from(b.size.height));
    // The measured bounds are inside the divider: one device pixel, so 1 pt on a 1x display.
    let hairline = cx
        .update(|window, _| 1.0 / window.scale_factor().max(1.0))
        .map_err(|e| e.to_string())?;
    println!("selftest: timeline height {before:?} -> {after:?}, divider {hairline}");
    if before.zip(after).is_none_or(|(b, a)| (b - a).abs() < 0.5)
        || after.is_none_or(|h| (h + hairline - tokens::TIMELINE_HEIGHT_COLLAPSED).abs() > 0.01)
    {
        return Err("view.toggle_timeline did not collapse the timeline to 28 pt".into());
    }
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(crate::commands::registry::ToggleTimeline), cx);
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, 150).await;
    // The viewport follows every layout change at the right pixel size.
    let s = snap(cx, ws)?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let want = (
        (f32::from(s.bounds.size.width) * s.scale).round() as u32,
        (f32::from(s.bounds.size.height) * s.scale).round() as u32,
    );
    if s.size_px != want {
        return Err(format!(
            "after toggles the viewport is {:?}, want {want:?}",
            s.size_px
        ));
    }

    // F6 / shift-F6 walk the regions in order.
    ws.update_in(cx, |w, window, cx| {
        w.focus_region(Region::Toolbar, window, cx);
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, 100).await;
    let mut seen = vec![region(cx)?];
    for _ in 0..5 {
        key(cx, "f6")?;
        sleep(cx, 80).await;
        seen.push(region(cx)?);
    }
    println!("selftest: F6 order {seen:?}");
    let want: Vec<_> = [
        Region::Toolbar,
        Region::Sidebar,
        Region::Viewport,
        Region::Inspector,
        Region::Timeline,
        Region::Toolbar,
    ]
    .into_iter()
    .map(Some)
    .collect();
    if seen != want {
        return Err(format!("F6 order {seen:?}, want {want:?}"));
    }
    key(cx, "shift-f6")?;
    sleep(cx, 80).await;
    if region(cx)? != Some(Region::Timeline) {
        return Err("shift-F6 from the toolbar did not reach the timeline".into());
    }

    // cmd-0 is bound in the Workspace context (task 2.31): it zooms to fit wherever focus is in
    // the main window, here the timeline (F6 left focus there) and then the viewport.
    let count = |cx: &mut AsyncWindowContext| {
        ws.read_with(cx, |w, cx| w.viewport.read(cx).zoom_to_fit_count())
            .map_err(|e| e.to_string())
    };
    let c0 = count(cx)?;
    key(cx, "cmd-0")?;
    sleep(cx, 80).await;
    let c1 = count(cx)?;
    if c1 != c0 + 1 {
        return Err(format!(
            "cmd-0 with the {:?} focused did not zoom to fit",
            region(cx)?
        ));
    }
    ws.update_in(cx, |w, window, cx| {
        w.focus_region(Region::Viewport, window, cx);
    })
    .map_err(|e| e.to_string())?;
    sleep(cx, 80).await;
    let a = snap(cx, ws)?;
    key(cx, "cmd-0")?;
    sleep(cx, 200).await;
    let b = snap(cx, ws)?;
    println!(
        "selftest: cmd-0 zoom_to_fit {c0} -> {c1} (timeline focused) -> {} (viewport focused), frames {}->{}",
        count(cx)?,
        a.frames,
        b.frames
    );
    if count(cx)? != c1 + 1 || b.frames <= a.frames {
        return Err("cmd-0 did not zoom to fit in the focused viewport".into());
    }
    // The menu and shell steps need every panel, also on a small display.
    set_panels(ws, cx, PanelIntent::Open)?;
    ws.update_in(cx, |w, window, cx| window.focus(&w.focus_handle(cx), cx))
        .map_err(|e| e.to_string())?;
    sleep(cx, 80).await;
    println!("selftest: shell title, toggles, F6 and cmd-0 ok");
    Ok(())
}
