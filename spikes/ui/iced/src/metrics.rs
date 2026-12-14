//! Frame-timing instrumentation shared by all bake-off candidates.
//!
//! `frame_encoded()` is called from the cube primitive's `render`, i.e. once per
//! iced frame that contains the cube. iced submits and presents that same
//! command encoder right after the widget tree is rendered (same call stack,
//! `iced_wgpu::Renderer::present`), so this timestamp precedes `present()` by
//! well under a millisecond.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub static START: OnceLock<Instant> = OnceLock::new();
pub static FIRST_FRAME: AtomicBool = AtomicBool::new(false);
pub static FRAMES: AtomicU64 = AtomicU64::new(0);

struct Window {
    last: Option<Instant>,
    window_start: Option<Instant>,
    intervals_ms: Vec<f64>,
    all_fps: Vec<f64>,
    all_intervals_ms: Vec<f64>,
}

static WIN: Mutex<Window> = Mutex::new(Window {
    last: None,
    window_start: None,
    intervals_ms: Vec::new(),
    all_fps: Vec::new(),
    all_intervals_ms: Vec::new(),
});

pub fn start() {
    let _ = START.set(Instant::now());
}

pub fn since_start_ms() -> f64 {
    START.get().map(|s| s.elapsed().as_secs_f64() * 1000.0).unwrap_or(0.0)
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    v[i]
}

pub fn frame_encoded() {
    let now = Instant::now();
    FRAMES.fetch_add(1, Ordering::Relaxed);
    if !FIRST_FRAME.swap(true, Ordering::SeqCst) {
        println!("FIRST_PRESENT_MS={:.1}", since_start_ms());
    }
    let Ok(mut w) = WIN.lock() else { return };
    if let Some(last) = w.last {
        let dt = (now - last).as_secs_f64() * 1000.0;
        w.intervals_ms.push(dt);
        w.all_intervals_ms.push(dt);
    }
    w.last = Some(now);
    let ws = *w.window_start.get_or_insert(now);
    let span = (now - ws).as_secs_f64();
    if span >= 2.0 {
        let n = w.intervals_ms.len();
        let fps = n as f64 / span;
        let mut iv = std::mem::take(&mut w.intervals_ms);
        let (p50, p95) = (pct(&mut iv, 0.5), pct(&mut iv, 0.95));
        println!("fps={fps:.1} frame_ms p50={p50:.2} p95={p95:.2} (n={n})");
        w.all_fps.push(fps);
        w.window_start = Some(now);
    }
}

pub fn summary() {
    let Ok(mut w) = WIN.lock() else { return };
    let mut all = std::mem::take(&mut w.all_intervals_ms);
    let fps = &w.all_fps;
    let mean_fps = if fps.is_empty() { 0.0 } else { fps.iter().sum::<f64>() / fps.len() as f64 };
    let (p50, p95) = (pct(&mut all, 0.5), pct(&mut all, 0.95));
    println!(
        "SUMMARY frames={} mean_fps={mean_fps:.1} frame_ms p50={p50:.2} p95={p95:.2} uptime_ms={:.0}",
        FRAMES.load(Ordering::Relaxed),
        since_start_ms()
    );
}
