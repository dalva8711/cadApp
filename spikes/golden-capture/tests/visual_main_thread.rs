//! Path (a): `harness = false`; `main` creates ONE MacPlatform on the main thread and runs the
//! cases serially with `VisualTestAppContext`.
use gpui::{AppContext as _, px, size};
use gpui_component::Root;
use spike_golden_capture::*;
use std::rc::Rc;
use std::time::Instant;

fn main() {
    let tag = std::env::var("TAG").unwrap_or_else(|_| "run".into());
    let t0 = Instant::now();
    let platform = gpui_platform::current_platform(false);
    println!("platform created in {:?}", t0.elapsed());
    let t1 = Instant::now();
    let mut cx = gpui::VisualTestAppContext::with_asset_source(Rc::clone(&platform), std::sync::Arc::new(Assets));
    println!("context created in {:?}", t1.elapsed());
    cx.update(|cx| init(cx, false));

    let mut fail = false;
    for dark in [false, true] {
        let name = if dark { "dark" } else { "light" };
        cx.update(|cx| set_theme(cx, dark));
        let t = Instant::now();
        let win = cx
            .open_offscreen_window(size(px(W), px(H)), |w, cx| {
                let v = cx.new(|_| Gallery);
                cx.new(|cx| Root::new(v, w, cx))
            })
            .expect("window");
        println!("[{name}] window opened in {:?}", t.elapsed());
        let h: gpui::AnyWindowHandle = win.into();
        let mut shots = Vec::new();
        for i in 0..2 {
            let t = Instant::now();
            cx.run_until_parked();
            cx.update_window(h, |_, w, cx| w.draw(cx).clear(cx)).ok();
            let img = cx.capture_screenshot(h).expect("capture");
            println!("[{name}] capture {i}: {}x{} in {:?}, {} colors", img.width(), img.height(), t.elapsed(), distinct_colors(&img));
            shots.push(img);
        }
        let d = diff(&shots[0], &shots[1]);
        println!("[{name}] same-window recapture: {d:?}");
        if !d.identical { fail = true; }
        shots[0].save(out_dir().join(format!("main-{tag}-{name}.png"))).unwrap();
    }
    println!("{}", if fail { "RESULT: NOT byte-identical" } else { "RESULT: byte-identical in-process" });
    std::process::exit(if fail { 1 } else { 0 });
}
