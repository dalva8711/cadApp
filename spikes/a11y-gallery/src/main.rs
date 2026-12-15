//! Native mode: opens the gallery window and walks NSAccessibility (`accessibilityChildren`)
//! in-process from the window's content view, dumping role / subrole / title / label / value /
//! min / max / enabled / focused / selected / expanded / identifier to `out/native-tree.txt`.
//! Needs no AX permission (we query our own views). Exits when done. Task 2.9.
//!
//! Run: `cargo run --release` (writes out/native-tree.txt, prints NATIVE_DONE).

use a11y_gallery::{AppAssets, Gallery};
use gpui::{
    App, AppContext as _, Bounds, Context, IntoElement, ParentElement as _, Render, Styled as _, Window,
    WindowBounds, WindowOptions, div, px, size,
};
use gpui_component::{Root, WindowExt as _, notification::Notification};
use objc2::runtime::{AnyObject, Sel};
use objc2::{class, msg_send};
use std::ffi::CStr;
use std::fmt::Write as _;
use std::time::Duration;

fn cstr(o: *mut AnyObject) -> Option<String> {
    if o.is_null() {
        return None;
    }
    // SAFETY: `o` is a non-nil NSObject; `description` returns an NSString, UTF8String a C string.
    unsafe {
        let d: *mut AnyObject = msg_send![o, description];
        if d.is_null() {
            return None;
        }
        let p: *const std::ffi::c_char = msg_send![d, UTF8String];
        if p.is_null() { None } else { Some(CStr::from_ptr(p).to_string_lossy().into_owned()) }
    }
}

/// Calls an object-returning getter, only if the receiver responds to it.
///
/// # Safety
/// `o` must be a live, non-nil NSObject and `sel` a zero-argument getter returning an object.
unsafe fn obj(o: *mut AnyObject, sel: Sel) -> Option<String> {
    // SAFETY: caller guarantees; respondsToSelector is checked first.
    unsafe {
        let ok: bool = msg_send![o, respondsToSelector: sel];
        if !ok {
            return Some("<no-selector>".into());
        }
        let r: *mut AnyObject = msg_send![o, performSelector: sel];
        cstr(r)
    }
}

/// BOOL getter, only if the receiver responds to it (`n/a` otherwise).
macro_rules! flag {
    ($o:expr, $sel:ident) => {{
        let ok: bool = msg_send![$o, respondsToSelector: objc2::sel!($sel)];
        if !ok {
            "n/a"
        } else {
            let r: bool = msg_send![$o, $sel];
            if r { "yes" } else { "no" }
        }
    }};
}

fn walk(o: *mut AnyObject, depth: usize, out: &mut String, count: &mut usize) {
    if o.is_null() || depth > 40 || *count > 3000 {
        return;
    }
    *count += 1;
    let pad = "  ".repeat(depth);
    // SAFETY: NSAccessibility getters on live objects on the main thread, each guarded by respondsToSelector.
    unsafe {
        let g = |s: Sel| obj(o, s).unwrap_or_default();
        let role = g(objc2::sel!(accessibilityRole));
        let sub = g(objc2::sel!(accessibilitySubrole));
        let rdesc = g(objc2::sel!(accessibilityRoleDescription));
        let title = g(objc2::sel!(accessibilityTitle));
        let label = g(objc2::sel!(accessibilityLabel));
        let help = g(objc2::sel!(accessibilityHelp));
        let value = g(objc2::sel!(accessibilityValue));
        let min = g(objc2::sel!(accessibilityMinValue));
        let max = g(objc2::sel!(accessibilityMaxValue));
        let ident = g(objc2::sel!(accessibilityIdentifier));
        let expanded = flag!(o, isAccessibilityExpanded);
        let level = g(objc2::sel!(accessibilityDisclosureLevel));
        let enabled = flag!(o, isAccessibilityEnabled);
        let focused = flag!(o, isAccessibilityFocused);
        let selected = flag!(o, isAccessibilitySelected);
        let _ = writeln!(
            out,
            "{pad}- role={role} sub={sub:?} rdesc={rdesc:?} title={title:?} label={label:?} help={help:?} value={value:?} min={min:?} max={max:?} id={ident:?} enabled={enabled} focused={focused} selected={selected} expanded={expanded} level={level}"
        );
        let has: bool = msg_send![o, respondsToSelector: objc2::sel!(accessibilityChildren)];
        if !has {
            return;
        }
        let kids: *mut AnyObject = msg_send![o, accessibilityChildren];
        if kids.is_null() {
            return;
        }
        let n: usize = msg_send![kids, count];
        for i in 0..n {
            let k: *mut AnyObject = msg_send![kids, objectAtIndex: i];
            walk(k, depth + 1, out, count);
        }
    }
}

fn content_view() -> *mut AnyObject {
    // SAFETY: AppKit getters on the main thread.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let windows: *mut AnyObject = msg_send![app, windows];
        let n: usize = msg_send![windows, count];
        for i in 0..n {
            let w: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            let visible: bool = msg_send![w, isVisible];
            if visible {
                let cv: *mut AnyObject = msg_send![w, contentView];
                if !cv.is_null() {
                    return cv;
                }
            }
        }
    }
    std::ptr::null_mut()
}

fn walk_all(label: &str) -> (String, usize) {
    let mut out = String::new();
    let mut count = 0;
    // SAFETY: AppKit getters on the main thread.
    unsafe {
        let cv = content_view();
        let w: *mut AnyObject = msg_send![cv, window];
        let occ: usize = msg_send![w, occlusionState];
        let key: bool = msg_send![w, isKeyWindow];
        let onscreen: bool = msg_send![w, isOnActiveSpace];
        println!("  window occlusionState={occ} key={key} onActiveSpace={onscreen}");
    }
    walk(content_view(), 0, &mut out, &mut count);
    println!("walk {label}: {count} nodes (host renders so far: {})", FRAMES.load(std::sync::atomic::Ordering::Relaxed));
    (out, count)
}

static FRAMES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct Host {
    gallery: gpui::Entity<Gallery>,
}
impl Render for Host {
    fn render(&mut self, w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Keep frames flowing (an idle GPUI window draws none, and the tree is built during a draw).
        FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        w.request_animation_frame();
        div().size_full().child(self.gallery.clone())
    }
}

fn main() {
    let app = gpui_platform::application().with_assets(AppAssets);
    app.run(|cx: &mut App| {
        gpui_component::init(cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(760.)), cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions { title: Some("a11y gallery".into()), appears_transparent: true, traffic_light_position: Some(gpui::point(px(18.), px(19.))) }),
                window_background: gpui::WindowBackgroundAppearance::Blurred,
                ..Default::default()
            },
            |window, cx| {
                let gallery = cx.new(|cx| Gallery::new(window, cx));
                let host = cx.new(|_| Host { gallery });
                cx.new(|cx| Root::new(host, window, cx))
            },
        );
        cx.activate(true);
        cx.spawn(async move |cx| {
            let Ok(window) = opening.await else {
                println!("NATIVE_FAIL: open_window");
                std::process::exit(1);
            };
            let ex = cx.background_executor().clone();
            let t = |ms| ex.timer(Duration::from_millis(ms));
            t(1500).await;
            let any: gpui::AnyWindowHandle = window.into();
            // Like the Phase 1 SELFTEST: make our window key and front so GPUI treats it as visible.
            // SAFETY: AppKit calls on the main thread (GPUI's foreground executor).
            unsafe {
                let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![app, activateIgnoringOtherApps: true];
                let cv = content_view();
                if !cv.is_null() {
                    let w: *mut AnyObject = msg_send![cv, window];
                    let _: () = msg_send![w, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
                    let vis: bool = msg_send![w, isVisible];
                    let key: bool = msg_send![w, isKeyWindow];
                    let occ: usize = msg_send![w, occlusionState];
                    let cls: *mut AnyObject = msg_send![cv, className];
                    println!("contentView class={:?}", cstr(cls));
                    let windows: *mut AnyObject = msg_send![app, windows];
                    let nw: usize = msg_send![windows, count];
                    println!("nswindows={nw}");
                    println!("window visible={vis} key={key} occlusionState={occ} (2 = visible)");
                }
            }
            t(300).await;
            // First walk activates the accesskit adapter (lazy, on first accessibilityChildren).
            let (_, n0) = walk_all("first (activation)");
            let _ = cx.update_window(any, |_, window, cx| {
                window.push_notification(Notification::success("Exported bracket.stl").title("Export finished"), cx);
            });
            // Wait for GPUI to build the tree on a later frame; request redraws and retry.
            let (mut txt, mut n1) = (String::new(), 0);
            for attempt in 0..10 {
                t(400).await;
                let _ = cx.update_window(any, |_, window, _| window.refresh());
                t(200).await;
                (txt, n1) = walk_all(&format!("retry {attempt}"));
                if n1 > 10 {
                    break;
                }
            }
            std::fs::create_dir_all("out").ok();
            let header = format!("# native NSAccessibility walk (first walk {n0} nodes, second walk {n1} nodes)\n");
            std::fs::write("out/native-tree.txt", header + &txt).ok();
            println!("NATIVE_DONE");
            std::process::exit(0);
        })
        .detach();
    });
}
