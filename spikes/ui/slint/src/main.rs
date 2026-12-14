//! Slint 1.19 mock screen for the cadApp UI bake-off (Phase 1, task 1.11b). Throwaway spike.
//!
//! Viewport mechanism: wgpu 30 renders the cube offscreen into an `Rgba8Unorm` texture on Slint's
//! own `wgpu::Device`/`Queue` (obtained from the rendering notifier). The texture is imported once
//! per size with `slint::Image::try_from(wgpu::Texture)` and Slint's Skia renderer samples it
//! while compositing the UI. No CPU readback and no extra copy: our render pass resolves MSAA
//! straight into the texture Slint draws.
//!
//! Env contract: THEME=light|dark, RUN_SECS=N, PAUSE=1, SELFTEST=1 (see docs/specs/ui-spike/slint.md).
mod renderer;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use renderer::{Camera, Renderer};
use slint::{ComponentHandle, GraphicsAPI, RenderingState};

slint::include_modules!();

/// Milliseconds since this process was exec'd (kernel process start time, not `main()`).
fn ms_since_process_start() -> f64 {
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        let n = libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        );
        if n != size {
            return f64::NAN;
        }
        let start = info.pbi_start_tvsec as f64 * 1000.0 + info.pbi_start_tvusec as f64 / 1000.0;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
        now - start
    }
}

fn percentile(v: &mut [f32], p: f32) -> f32 {
    if v.is_empty() {
        return f32::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let i = ((v.len() - 1) as f32 * p).round() as usize;
    v[i]
}

#[derive(Default)]
struct Window2s {
    intervals_ms: Vec<f32>,
    render_cpu_ms: Vec<f32>,
}

struct State {
    renderer: Option<Renderer>,
    cam: Camera,
    spin: f32,
    paused: bool,
    dragging: bool,
    last_frame: Option<Instant>,
    texture_live: bool,
    first_present: bool,
    window: Window2s,
    all_intervals_ms: Vec<f32>,
    total_frames: u64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paused = std::env::var("PAUSE").is_ok_and(|v| v == "1");
    let selftest = std::env::var("SELFTEST").is_ok_and(|v| v == "1");
    let run_secs: Option<f64> = std::env::var("RUN_SECS").ok().and_then(|v| v.parse().ok());

    // wgpu 30 behind `unstable-wgpu-30`. Validation on so wgpu errors are surfaced.
    let mut settings = slint::wgpu_30::WGPUSettings::default();
    settings.instance_flags |= slint::wgpu_30::wgpu::InstanceFlags::VALIDATION;
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("skia".into())
        .require_wgpu_30(slint::wgpu_30::WGPUConfiguration::Automatic(settings))
        .with_winit_window_attributes_hook(|attrs| {
            use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
            attrs
                .with_inner_size(slint::winit_030::winit::dpi::LogicalSize::new(1440.0, 900.0))
                .with_titlebar_transparent(true)
                .with_fullsize_content_view(true)
                .with_title_hidden(true)
        })
        .select()?;

    let app = App::new()?;
    match std::env::var("THEME").as_deref() {
        Ok("light") => app.set_theme_mode(1),
        Ok("dark") => app.set_theme_mode(2),
        _ => {}
    }
    // PALETTE=1 opens the command palette at start (for screenshots only).
    if std::env::var("PALETTE").is_ok_and(|v| v == "1") {
        app.set_palette_open(true);
    }

    let wgpu_errors = Arc::new(AtomicUsize::new(0));
    let state = Rc::new(RefCell::new(State {
        renderer: None,
        cam: Camera::default(),
        spin: 0.5,
        paused,
        dragging: false,
        last_frame: None,
        texture_live: false,
        first_present: false,
        window: Window2s::default(),
        all_intervals_ms: Vec::new(),
        total_frames: 0,
    }));
    let exit_code = Rc::new(std::cell::Cell::new(0i32));

    // ---------------------------------------------------------------- input -> camera
    {
        let st = state.clone();
        let w = app.as_weak();
        app.on_orbit(move |dx, dy| {
            st.borrow_mut().cam.orbit(dx, dy);
            if let Some(a) = w.upgrade() {
                a.window().request_redraw();
            }
        });
        let st = state.clone();
        app.on_orbit_begin(move || st.borrow_mut().dragging = true);
        let st = state.clone();
        app.on_orbit_end(move || st.borrow_mut().dragging = false);
        let st = state.clone();
        let w = app.as_weak();
        app.on_zoom(move |d| {
            st.borrow_mut().cam.zoom(d);
            if let Some(a) = w.upgrade() {
                a.window().request_redraw();
            }
        });
        let w = app.as_weak();
        app.on_theme_changed(move || {
            if let Some(a) = w.upgrade() {
                a.window().request_redraw();
            }
        });
    }

    // ---------------------------------------------------------------- the wgpu glue
    {
        let st = state.clone();
        let w = app.as_weak();
        let errs = wgpu_errors.clone();
        let selftest_started = Rc::new(std::cell::Cell::new(false));
        let exit_code = exit_code.clone();
        let state_for_test = state.clone();
        app.window().set_rendering_notifier(move |rs, api| {
            let Some(app) = w.upgrade() else { return };
            match rs {
                RenderingState::RenderingSetup => {
                    if let GraphicsAPI::WGPU30 { device, queue, .. } = api {
                        let errs = errs.clone();
                        device.on_uncaptured_error(Arc::new(move |e| {
                            errs.fetch_add(1, Ordering::Relaxed);
                            eprintln!("WGPU_ERROR {e}");
                        }));
                        st.borrow_mut().renderer = Some(Renderer::new(device, queue));
                    }
                }
                RenderingState::BeforeRendering => {
                    let mut s = st.borrow_mut();
                    let now = Instant::now();
                    if let Some(prev) = s.last_frame {
                        let dt = (now - prev).as_secs_f32();
                        if !s.paused {
                            s.spin += dt.min(0.1) * 0.6;
                        }
                    }
                    let scale = app.window().scale_factor();
                    let pw = (app.get_viewport_width() * scale).round() as u32;
                    let ph = (app.get_viewport_height() * scale).round() as u32;
                    let (cam, spin, dark) = (s.cam, s.spin, app.get_dark());
                    let Some(r) = s.renderer.as_mut() else { return };
                    if r.ensure_size(pw, ph) {
                        let tex = r.targets.as_ref().map(|t| t.output.clone());
                        if let Some(tex) = tex {
                            match slint::Image::try_from(tex) {
                                Ok(img) => app.set_viewport_texture(img),
                                Err(e) => eprintln!("texture import failed: {e:?}"),
                            }
                        }
                    }
                    let t0 = Instant::now();
                    r.render(&cam, spin, dark);
                    let cpu = t0.elapsed().as_secs_f32() * 1000.0;
                    s.window.render_cpu_ms.push(cpu);
                    s.texture_live = true;
                    if !s.paused {
                        app.window().request_redraw();
                    }
                }
                RenderingState::AfterRendering => {
                    let mut s = st.borrow_mut();
                    let now = Instant::now();
                    if let Some(prev) = s.last_frame {
                        let ms = (now - prev).as_secs_f32() * 1000.0;
                        s.window.intervals_ms.push(ms);
                        s.all_intervals_ms.push(ms);
                    }
                    s.last_frame = Some(now);
                    s.total_frames += 1;
                    if s.texture_live && !s.first_present {
                        s.first_present = true;
                        println!("FIRST_PRESENT_MS={:.1}", ms_since_process_start());
                        if selftest && !selftest_started.get() {
                            selftest_started.set(true);
                            let w2 = app.as_weak();
                            let st2 = state_for_test.clone();
                            let code = exit_code.clone();
                            slint::Timer::single_shot(Duration::from_millis(400), move || {
                                let Some(app) = w2.upgrade() else { return };
                                let res = run_selftest(&app, &st2);
                                match res {
                                    Ok(()) => println!("SELFTEST PASS"),
                                    Err(e) => {
                                        println!("SELFTEST FAIL: {e}");
                                        code.set(1);
                                    }
                                }
                                if std::env::var("RUN_SECS").is_err() {
                                    let _ = slint::quit_event_loop();
                                }
                            });
                        }
                    }
                }
                RenderingState::RenderingTeardown => {
                    st.borrow_mut().renderer = None;
                }
                _ => {}
            }
        })?;
    }

    // ---------------------------------------------------------------- 2 s stats
    let stats_timer = slint::Timer::default();
    {
        let st = state.clone();
        let w = app.as_weak();
        let errs = wgpu_errors.clone();
        stats_timer.start(slint::TimerMode::Repeated, Duration::from_secs(2), move || {
            let mut s = st.borrow_mut();
            let mut win = std::mem::take(&mut s.window);
            let n = win.intervals_ms.len();
            let fps = n as f32 / 2.0;
            let p50 = percentile(&mut win.intervals_ms, 0.5);
            let p95 = percentile(&mut win.intervals_ms, 0.95);
            let c50 = percentile(&mut win.render_cpu_ms, 0.5);
            let c95 = percentile(&mut win.render_cpu_ms, 0.95);
            let size = s.renderer.as_ref().and_then(|r| r.targets.as_ref()).map(|t| t.size).unwrap_or((0, 0));
            println!(
                "STATS fps={fps:.1} frame_p50={p50:.2}ms frame_p95={p95:.2}ms wgpu_cpu_p50={c50:.3}ms wgpu_cpu_p95={c95:.3}ms viewport={}x{} wgpu_errors={}",
                size.0,
                size.1,
                errs.load(Ordering::Relaxed)
            );
            if let Some(a) = w.upgrade() {
                let text = if n < 2 { "idle".into() } else { format!("{fps:.0} fps · {}×{}", size.0, size.1) };
                if a.get_viewport_stats() != text.as_str() {
                    a.set_viewport_stats(text.into());
                }
            }
        });
    }

    // ---------------------------------------------------------------- auto quit
    let quit_timer = slint::Timer::default();
    if let Some(secs) = run_secs {
        let st = state.clone();
        let errs = wgpu_errors.clone();
        quit_timer.start(slint::TimerMode::SingleShot, Duration::from_secs_f64(secs), move || {
            let s = st.borrow();
            let mut all = s.all_intervals_ms.clone();
            // drop the first second (startup / shader compile) from the summary
            let skip = all.len().min(60);
            let mut steady: Vec<f32> = all.split_off(skip);
            let mean_fps = if steady.is_empty() { 0.0 } else { 1000.0 / (steady.iter().sum::<f32>() / steady.len() as f32) };
            println!(
                "SUMMARY frames={} steady_mean_fps={mean_fps:.1} steady_p50={:.2}ms steady_p95={:.2}ms wgpu_errors={}",
                s.total_frames,
                percentile(&mut steady.clone(), 0.5),
                percentile(&mut steady, 0.95),
                errs.load(Ordering::Relaxed)
            );
            let _ = slint::quit_event_loop();
        });
    }

    // RESIZE=1: scripted resize 1440x900 -> 1100x700 -> 1440x900 (watch `viewport=` in STATS).
    let resize_timer = slint::Timer::default();
    if std::env::var("RESIZE").is_ok_and(|v| v == "1") {
        let w = app.as_weak();
        let step = std::cell::Cell::new(0);
        resize_timer.start(slint::TimerMode::Repeated, Duration::from_millis(2500), move || {
            let Some(a) = w.upgrade() else { return };
            let (x, y) = if step.get() % 2 == 0 { (1100.0, 700.0) } else { (1440.0, 900.0) };
            step.set(step.get() + 1);
            println!("RESIZE -> {x}x{y}");
            a.window().set_size(slint::LogicalSize::new(x, y));
        });
    }

    app.run()?;
    let errors = wgpu_errors.load(Ordering::Relaxed);
    if errors > 0 {
        eprintln!("wgpu validation errors: {errors}");
        if exit_code.get() == 0 {
            exit_code.set(2);
        }
    }
    std::process::exit(exit_code.get());
}

// ---------------------------------------------------------------- in-process self-test
fn run_selftest(app: &App, st: &Rc<RefCell<State>>) -> Result<(), String> {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    use slint::LogicalPosition;
    let w = app.window();
    let send = |e: WindowEvent| w.dispatch_event(e);
    let at = |x: f32, y: f32| LogicalPosition::new(x, y);
    let key = |t: slint::SharedString| {
        send(WindowEvent::KeyPressed { text: t.clone() });
        send(WindowEvent::KeyReleased { text: t });
    };
    let drag = |x0: f32, y0: f32, dx: f32, dy: f32| {
        send(WindowEvent::PointerMoved { position: at(x0, y0) });
        send(WindowEvent::PointerPressed { position: at(x0, y0), button: PointerEventButton::Left });
        for i in 1..=10 {
            let f = i as f32 / 10.0;
            send(WindowEvent::PointerMoved { position: at(x0 + dx * f, y0 + dy * f) });
        }
        send(WindowEvent::PointerReleased { position: at(x0 + dx, y0 + dy), button: PointerEventButton::Left });
    };

    // 1. orbit drag inside the viewport changes the camera
    let cx = app.get_vp_x() + app.get_viewport_width() / 2.0;
    let cy = app.get_vp_y() + app.get_viewport_height() / 2.0;
    let before = st.borrow().cam;
    drag(cx, cy, 200.0, 60.0);
    let after = st.borrow().cam;
    if (after.yaw - before.yaw).abs() < 1e-3 || (after.pitch - before.pitch).abs() < 1e-3 {
        return Err(format!("orbit drag did not change camera (yaw {} -> {}, pitch {} -> {})", before.yaw, after.yaw, before.pitch, after.pitch));
    }
    println!("  ok orbit: yaw {:.3} -> {:.3}, pitch {:.3} -> {:.3}", before.yaw, after.yaw, before.pitch, after.pitch);

    // 1b. a drag that starts on the sidebar and ends over the viewport must not orbit
    let before = st.borrow().cam;
    drag(120.0, 200.0, cx - 120.0, 100.0);
    let after = st.borrow().cam;
    if (after.yaw - before.yaw).abs() > 1e-6 {
        return Err("drag starting on the sidebar leaked into the viewport orbit".into());
    }
    println!("  ok sidebar drag does not leak into the viewport");

    // 2. Cmd+K opens the palette (Slint maps Command to the `control` modifier on macOS)
    if app.get_palette_open() {
        return Err("palette open before Cmd+K".into());
    }
    send(WindowEvent::KeyPressed { text: Key::Control.into() });
    key("k".into());
    send(WindowEvent::KeyReleased { text: Key::Control.into() });
    if !app.get_palette_open() {
        return Err("Cmd+K did not open the palette".into());
    }
    println!("  ok Cmd+K opened the palette");
    key(Key::Escape.into());
    if app.get_palette_open() {
        return Err("Escape did not close the palette".into());
    }
    println!("  ok Escape closed the palette");

    // 3. tool shortcuts
    let cases: [(&str, bool, &str); 10] = [
        ("e", false, "extrude"),
        ("v", false, "select"),
        ("s", false, "sketch"),
        ("l", false, "line"),
        ("r", false, "rect"),
        ("c", false, "circle"),
        ("R", true, "revolve"),
        ("f", false, "fillet"),
        ("h", false, "hole"),
        ("m", false, "measure"),
    ];
    for (k, shift, want) in cases {
        if shift {
            send(WindowEvent::KeyPressed { text: Key::Shift.into() });
        }
        key(k.into());
        if shift {
            send(WindowEvent::KeyReleased { text: Key::Shift.into() });
        }
        let got = app.get_active_tool();
        if got != want {
            return Err(format!("shortcut {}{k} -> active tool {got}, expected {want}", if shift { "Shift+" } else { "" }));
        }
    }
    println!("  ok 10 tool shortcuts switched the active tool");

    // 4. scrub the Width label
    let v0 = app.get_width_mm();
    let (sx, sy) = (app.get_scrub_x() + 12.0, app.get_scrub_y() + 14.0);
    drag(sx, sy, 100.0, 0.0);
    let v1 = app.get_width_mm();
    if (v1 - v0).abs() < 1e-3 {
        return Err(format!("scrub did not change Width ({v0})"));
    }
    println!("  ok scrub: Width {v0:.2} mm -> {v1:.2} mm");

    #[cfg(feature = "a11y-probe")]
    a11y_probe(app)?;

    Ok(())
}

/// Checks Slint's accessibility tree (the data its AccessKit adapter exposes to VoiceOver).
#[cfg(feature = "a11y-probe")]
fn a11y_probe(app: &App) -> Result<(), String> {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    for label in ["Select", "Extrude", "Fillet", "Measure", "Command palette", "Toggle sidebar"] {
        let e = ElementHandle::find_by_accessible_label(app, label)
            .next()
            .ok_or_else(|| format!("a11y: no element labelled {label:?}"))?;
        if e.accessible_role() != Some(AccessibleRole::Button) {
            return Err(format!("a11y: {label:?} role {:?}", e.accessible_role()));
        }
    }
    for label in ["Width", "Depth", "Height", "Fillet radius"] {
        let e = ElementHandle::find_by_accessible_label(app, label)
            .find(|e| e.accessible_role() == Some(AccessibleRole::Spinbox))
            .ok_or_else(|| format!("a11y: no spinbox labelled {label:?}"))?;
        let v = e.accessible_value().unwrap_or_default();
        if !v.ends_with("millimeters") {
            return Err(format!("a11y: {label:?} value {v:?}"));
        }
    }
    // invoke a toolbar button through its accessibility action, as VoiceOver would
    let b = ElementHandle::find_by_accessible_label(app, "Hole").next().ok_or("a11y: Hole")?;
    b.invoke_accessible_default_action();
    if app.get_active_tool() != "hole" {
        return Err("a11y: default action on Hole did not activate the tool".into());
    }
    println!("  ok a11y tree: 6 buttons + 4 mm spinboxes labelled; AX default action works");
    Ok(())
}
