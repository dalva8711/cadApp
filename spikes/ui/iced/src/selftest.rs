//! In-process synthetic input for SELFTEST=1.
//!
//! Global CGEvent posting needs the Accessibility permission (not granted), so we
//! build `NSEvent`s targeted at our own window number and enqueue them with
//! `-[NSApplication postEvent:atStart:]`. They then travel the normal AppKit ->
//! winit -> iced path (NSApp sendEvent -> NSWindow sendEvent -> WinitView), which
//! is the same path real input takes.
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindowButton};
use objc2_foundation::{MainThreadMarker, NSPoint, NSString};
use std::ffi::c_void;

#[derive(Debug, Clone)]
pub enum Synth {
    /// Left-button drag in iced logical coordinates (top-left origin).
    Drag { from: (f64, f64), to: (f64, f64), steps: u32 },
    /// Key press + release. `cmd` wraps it in Command flagsChanged events.
    /// Single left click.
    Click { at: (f64, f64) },
    Key { chars: &'static str, code: u16, cmd: bool },
}

fn view_from(ptr: *mut c_void) -> Option<&'static NSView> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: ptr is the live `ns_view` from winit's AppKitWindowHandle; we only use
    // it synchronously on the main thread inside `window::run`.
    Some(unsafe { &*(ptr as *const NSView) })
}

pub fn post(ns_view: *mut c_void, events: &[Synth]) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("window::run callback not on main thread")?;
    let view = view_from(ns_view).ok_or("null ns_view")?;
    let window = view.window().ok_or("view has no window")?;
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    window.makeKeyAndOrderFront(None);
    let wnum = window.windowNumber();
    let h = view.bounds().size.height;
    let flipped = view.isFlipped();
    let to_win = |x: f64, y: f64| -> NSPoint {
        let p = NSPoint::new(x, if flipped { y } else { h - y });
        view.convertPoint_toView(p, None)
    };
    let mouse = |ty: NSEventType, x: f64, y: f64| -> Option<Retained<NSEvent>> {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            ty,
            to_win(x, y),
            NSEventModifierFlags::empty(),
            0.0,
            wnum,
            None,
            0,
            1,
            if ty == NSEventType::LeftMouseUp { 0.0 } else { 1.0 },
        )
    };
    let key = |ty: NSEventType, chars: &str, code: u16, flags: NSEventModifierFlags| -> Option<Retained<NSEvent>> {
        let s = NSString::from_str(chars);
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            ty,
            NSPoint::new(0.0, 0.0),
            flags,
            0.0,
            wnum,
            None,
            &s,
            &s,
            false,
            code,
        )
    };
    let mut queue: Vec<Retained<NSEvent>> = Vec::new();
    for e in events {
        match *e {
            Synth::Drag { from, to, steps } => {
                queue.extend(mouse(NSEventType::MouseMoved, from.0, from.1));
                queue.extend(mouse(NSEventType::LeftMouseDown, from.0, from.1));
                for i in 1..=steps {
                    let t = i as f64 / steps as f64;
                    let (x, y) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                    queue.extend(mouse(NSEventType::LeftMouseDragged, x, y));
                }
                queue.extend(mouse(NSEventType::LeftMouseUp, to.0, to.1));
            }
            Synth::Click { at } => {
                queue.extend(mouse(NSEventType::MouseMoved, at.0, at.1));
                queue.extend(mouse(NSEventType::LeftMouseDown, at.0, at.1));
                queue.extend(mouse(NSEventType::LeftMouseUp, at.0, at.1));
            }
            Synth::Key { chars, code, cmd } => {
                let f = if cmd { NSEventModifierFlags::Command } else { NSEventModifierFlags::empty() };
                if cmd {
                    queue.extend(key(NSEventType::FlagsChanged, "", 55, f));
                }
                queue.extend(key(NSEventType::KeyDown, chars, code, f));
                queue.extend(key(NSEventType::KeyUp, chars, code, f));
                if cmd {
                    queue.extend(key(NSEventType::FlagsChanged, "", 55, NSEventModifierFlags::empty()));
                }
            }
        }
    }
    for ev in queue {
        app.postEvent_atStart(&ev, false);
    }
    Ok(())
}

/// Vertically centers the traffic-light buttons in our 52 pt unified toolbar
/// (winit only offers a 28 pt transparent titlebar). Cosmetic; re-applied on resize.
pub fn center_traffic_lights(ns_view: *mut c_void, toolbar_h: f64) {
    let Some(_mtm) = MainThreadMarker::new() else { return };
    let Some(view) = view_from(ns_view) else { return };
    let Some(window) = view.window() else { return };
    let x0 = 20.0;
    for (i, b) in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton]
        .into_iter()
        .enumerate()
    {
        if let Some(btn) = window.standardWindowButton(b) {
            // Grow the titlebar container (NSTitlebarContainerView) to the toolbar height,
            // then center the buttons inside it (same trick Electron's trafficLightPosition uses).
            let Some(sup) = (unsafe { btn.superview() }) else { continue };
            if let Some(container) = unsafe { sup.superview() } {
                let wh = window.frame().size.height;
                let mut cf = container.frame();
                cf.size.height = toolbar_h;
                cf.origin.y = wh - toolbar_h;
                container.setFrame(cf);
            }
            let f = btn.frame();
            let y = (toolbar_h - f.size.height) / 2.0;
            btn.setFrameOrigin(NSPoint::new(x0 + i as f64 * 20.0, y));
        }
    }
}
