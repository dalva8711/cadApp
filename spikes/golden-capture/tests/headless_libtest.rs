//! Path (b): `HeadlessAppContext` + `current_headless_renderer` under the normal libtest harness.
use gpui::{AppContext as _, px, size};
use gpui_component::Root;
use spike_golden_capture::*;
use std::sync::Arc;
use std::time::Instant;

fn capture_pair(dark: bool) -> (image::RgbaImage, image::RgbaImage, image::RgbaImage) {
    let t = Instant::now();
    let ts = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = gpui::HeadlessAppContext::with_platform(ts, Arc::new(Assets), gpui_platform::current_headless_renderer);
    println!("[{}] ctx {:?} thread={:?}", dark, t.elapsed(), std::thread::current().name());
    cx.update(|cx| init(cx, dark));
    let win = cx
        .open_window(size(px(W), px(H)), |w, cx| {
            let v = cx.new(|_| Gallery);
            cx.new(|cx| Root::new(v, w, cx))
        })
        .expect("window");
    let h: gpui::AnyWindowHandle = win.into();
    let mut shots = Vec::new();
    for i in 0..2 {
        let t = Instant::now();
        cx.run_until_parked();
        cx.update_window(h, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        let img = cx.capture_screenshot(h).expect("capture");
        println!("[dark={dark}] capture {i}: {}x{} in {:?}, {} colors", img.width(), img.height(), t.elapsed(), distinct_colors(&img));
        shots.push(img);
    }
    // Fresh context, same input.
    drop(cx);
    let ts = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx2 = gpui::HeadlessAppContext::with_platform(ts, Arc::new(Assets), gpui_platform::current_headless_renderer);
    cx2.update(|cx| init(cx, dark));
    let win = cx2
        .open_window(size(px(W), px(H)), |w, cx| {
            let v = cx.new(|_| Gallery);
            cx.new(|cx| Root::new(v, w, cx))
        })
        .expect("window");
    let h: gpui::AnyWindowHandle = win.into();
    cx2.run_until_parked();
    cx2.update_window(h, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    let third = cx2.capture_screenshot(h).expect("capture");
    let mut it = shots.into_iter();
    (it.next().unwrap(), it.next().unwrap(), third)
}

fn check(dark: bool) {
    let name = if dark { "dark" } else { "light" };
    let (a, b, c) = capture_pair(dark);
    let tag = std::env::var("TAG").unwrap_or_else(|_| "run".into());
    a.save(out_dir().join(format!("headless-{tag}-{name}.png"))).unwrap();
    let d1 = diff(&a, &b);
    let d2 = diff(&a, &c);
    println!("[{name}] same-ctx recapture: {d1:?}\n[{name}] fresh-ctx: {d2:?}");
    assert!(distinct_colors(&a) > 10, "capture looks blank");
    assert!(d1.identical && d2.identical, "not byte-identical");
}

#[test]
fn light() { check(false) }
#[test]
fn dark() { check(true) }
