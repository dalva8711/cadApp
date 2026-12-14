//! Spike 1.3: can a GPUI window host a wgpu-rendered 3D viewport?
//!
//! MODE=surface  -> mechanism (a): wgpu -> IOSurface NV12 CVPixelBuffer -> gpui::surface()
//! MODE=native   -> mechanism (b): wgpu -> CAMetalLayer of an NSView hosted by gpui::NativeView
//! CUBES=N       -> draw an N^3 instanced grid of cubes (12 tris each) instead of one cube
//! RUN_SECS=S    -> auto-quit after S seconds and print a summary (includes a resize test)
//! THEME=dark|light
//!
//! Throwaway code (see spikes/README.md).

mod nv12;
mod renderer;

use gpui::{
    AnyElement, App, Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    NativeView, ObjectFit, Pixels, Render, ScrollWheelEvent, Window, WindowBounds, WindowOptions,
    canvas, div, prelude::*, px, rgb, size, surface,
};
use gpui_platform::application;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Surface,
    Native,
}

struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn init_gpu() -> Gpu {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        flags: wgpu::InstanceFlags::VALIDATION | wgpu::InstanceFlags::DEBUG,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster_block(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("no Metal adapter");
    let (device, queue) =
        pollster_block(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
    device.on_uncaptured_error(std::sync::Arc::new(|e| {
        eprintln!("WGPU VALIDATION ERROR: {e}");
    }));
    Gpu { instance, adapter, device, queue }
}

/// Tiny blocking executor so we don't pull in pollster explicitly.
fn pollster_block<F: std::future::Future>(f: F) -> F::Output {
    use std::task::{Context as TCx, Poll, RawWaker, RawWakerVTable, Waker};
    fn noop(_: *const ()) {}
    fn clone(p: *const ()) -> RawWaker {
        RawWaker::new(p, &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    // SAFETY: the vtable functions are no-ops and never dereference the data pointer.
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut cx = TCx::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

struct NativeTarget {
    view: NativeView,
    _layer: Retained<AnyObject>,
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    configured: (u32, u32),
}

#[derive(Default)]
struct Stats {
    intervals_ms: Vec<f32>,
    gpu_cpu_ms: Vec<f32>,
    last_frame: Option<Instant>,
    window_start: Option<Instant>,
    window_frames: u32,
    drag_events: u32,
    scroll_events: u32,
    root_mouse_events: u32,
    reconfigures: u32,
    sizes_seen: Vec<(u32, u32)>,
}

struct Viewport {
    mode: Mode,
    gpu: Gpu,
    cube: renderer::CubeRenderer,
    nv12: Option<nv12::Nv12Path>,
    native: Option<NativeTarget>,
    last_buffer: Option<gpui::SurfaceSource>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    start: Instant,
    yaw: f32,
    pitch: f32,
    drag_from: Option<gpui::Point<Pixels>>,
    stats: Stats,
    run_secs: Option<f32>,
    resize_phase: u8,
    dark: bool,
    quitting: bool,
}

impl Viewport {
    fn new(mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let gpu = init_gpu();
        let cubes: u32 = std::env::var("CUBES").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let dark = std::env::var("THEME").map(|t| t == "dark").unwrap_or(false);
        let (cube_format, nv12, native) = match mode {
            Mode::Surface => (nv12::Nv12Path::RGBA_FORMAT, Some(nv12::Nv12Path::new(&gpu.device)), None),
            Mode::Native => {
                // SAFETY: plain AppKit/QuartzCore object creation on the main thread. The view
                // becomes layer-hosting (setLayer before setWantsLayer) so AppKit keeps the
                // CAMetalLayer's frame in sync with the view's frame, which GPUI owns.
                let (view, layer) = unsafe {
                    let layer: Retained<AnyObject> = msg_send![class!(CAMetalLayer), new];
                    let view: Retained<AnyObject> = msg_send![class!(NSView), new];
                    let _: () = msg_send![&*view, setLayer: &*layer];
                    let _: () = msg_send![&*view, setWantsLayer: true];
                    let _: () = msg_send![&*layer, setContentsScale: window.scale_factor() as f64];
                    let _: () = msg_send![&*layer, setOpaque: true];
                    (view, layer)
                };
                // SAFETY: `view` is a live NSView not in any hierarchy; GPUI retains it.
                let native_view =
                    unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx) }.expect("native view");
                // SAFETY: `layer` is a live CAMetalLayer that we keep alive in NativeTarget
                // for as long as the wgpu surface exists.
                let surface = unsafe {
                    gpu.instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                        Retained::as_ptr(&layer) as *mut std::ffi::c_void,
                    ))
                }
                .expect("surface from CAMetalLayer");
                let caps = surface.get_capabilities(&gpu.adapter);
                let format = caps
                    .formats
                    .iter()
                    .copied()
                    .find(|f| *f == wgpu::TextureFormat::Bgra8UnormSrgb)
                    .unwrap_or(caps.formats[0]);
                let bg = if dark { rgb(0x1e1e20) } else { rgb(0xe9ebef) };
                native_view.set_background(bg, cx);
                (
                    format,
                    None,
                    Some(NativeTarget { view: native_view, _layer: layer, surface, format, configured: (0, 0) }),
                )
            }
        };
        let cube = renderer::CubeRenderer::new(&gpu.device, cube_format, cubes);
        eprintln!(
            "mode={mode:?} adapter={:?} triangles={} wgpu=31 gpui=0.3.0",
            gpu.adapter.get_info().name,
            cube.triangles
        );
        Self {
            mode,
            gpu,
            cube,
            nv12,
            native,
            last_buffer: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            start: Instant::now(),
            yaw: 0.0,
            pitch: 0.0,
            drag_from: None,
            stats: Stats::default(),
            run_secs: std::env::var("RUN_SECS").ok().and_then(|s| s.parse().ok()),
            resize_phase: 0,
            dark,
            quitting: false,
        }
    }

    fn clear_color(&self) -> wgpu::Color {
        // Linear values; the targets are sRGB so these encode to ~#1e1e20 / #e9ebef.
        if self.dark {
            wgpu::Color { r: 0.0129, g: 0.0129, b: 0.0144, a: 1.0 }
        } else {
            wgpu::Color { r: 0.815, g: 0.831, b: 0.863, a: 1.0 }
        }
    }

    /// Renders one wgpu frame at the viewport's current device-pixel size.
    fn render_gpu(&mut self, window: &Window) {
        let b = self.bounds.get();
        let scale = window.scale_factor();
        let w = (f32::from(b.size.width) * scale).round() as u32;
        let h = (f32::from(b.size.height) * scale).round() as u32;
        if w < 2 || h < 2 {
            return;
        }
        if self.stats.sizes_seen.last() != Some(&(w, h)) {
            self.stats.sizes_seen.push((w, h));
        }
        let t = self.start.elapsed().as_secs_f32();
        let clear = self.clear_color();
        let t0 = Instant::now();
        match self.mode {
            Mode::Surface => {
                let pb = self.nv12.as_mut().unwrap().render(
                    &self.gpu.device, &self.gpu.queue, &mut self.cube, w, h, t, self.yaw, self.pitch, clear,
                );
                if self.stats.gpu_cpu_ms.len() == 90 {
                    if let Ok(p) = std::env::var("DUMP") {
                        nv12::dump_ppm(&pb, &p);
                        eprintln!("dumped frame to {p}");
                    }
                }
                self.last_buffer = Some(pb.into());
            }
            Mode::Native => {
                let nt = self.native.as_mut().unwrap();
                if nt.configured != (w, h) {
                    nt.surface.configure(
                        &self.gpu.device,
                        &wgpu::SurfaceConfiguration {
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                            format: nt.format,
                            width: w,
                            height: h,
                            present_mode: wgpu::PresentMode::Fifo,
                            desired_maximum_frame_latency: 2,
                            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                            view_formats: vec![],
                            color_space: Default::default(),
                        },
                    );
                    nt.configured = (w, h);
                    self.stats.reconfigures += 1;
                }
                if self.stats.gpu_cpu_ms.len() == 90 {
                    // SAFETY: read-only AppKit/QuartzCore property getters on live objects, main thread.
                    unsafe {
                        let v: *mut AnyObject = msg_send![&*nt._layer, delegate];
                        let f: objc2_core_foundation::CGRect = msg_send![&*nt._layer, frame];
                        let ds: objc2_core_foundation::CGSize = msg_send![&*nt._layer, drawableSize];
                        let hidden: bool = msg_send![&*nt._layer, isHidden];
                        let sup: *mut AnyObject = msg_send![&*nt._layer, superlayer];
                        eprintln!("native check: layer frame={f:?} drawableSize={ds:?} hidden={hidden} has_superlayer={} delegate(view)={}", !sup.is_null(), !v.is_null());
                    }
                }
                let frame = match nt.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    other => {
                        eprintln!("get_current_texture: {:?}", std::mem::discriminant(&other));
                        nt.configured = (0, 0);
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                let mut enc = self.gpu.device.create_command_encoder(&Default::default());
                self.cube.encode(&self.gpu.device, &self.gpu.queue, &mut enc, &view, w, h, t, self.yaw, self.pitch, clear);
                self.gpu.queue.submit([enc.finish()]);
                self.gpu.queue.present(frame);
            }
        }
        self.stats.gpu_cpu_ms.push(t0.elapsed().as_secs_f32() * 1000.0);
    }

    fn tick_stats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        if let Some(last) = self.stats.last_frame {
            // Skip the first second (startup, shader compilation).
            if self.start.elapsed().as_secs_f32() > 1.0 {
                self.stats.intervals_ms.push((now - last).as_secs_f32() * 1000.0);
            }
        }
        self.stats.last_frame = Some(now);
        let ws = *self.stats.window_start.get_or_insert(now);
        self.stats.window_frames += 1;
        if (now - ws).as_secs_f32() >= 2.0 {
            let n = self.stats.gpu_cpu_ms.len().min(self.stats.window_frames as usize).max(1);
            let recent = &self.stats.gpu_cpu_ms[self.stats.gpu_cpu_ms.len().saturating_sub(n)..];
            eprintln!(
                "[{:5.1}s] fps={:6.1} wgpu-cpu-mean={:.2}ms size={:?} drags={} scrolls={}",
                self.start.elapsed().as_secs_f32(),
                self.stats.window_frames as f32 / (now - ws).as_secs_f32(),
                recent.iter().sum::<f32>() / recent.len().max(1) as f32,
                self.stats.sizes_seen.last()
                , self.stats.drag_events, self.stats.scroll_events
            );
            self.stats.window_start = Some(now);
            self.stats.window_frames = 0;
        }
        // Scripted resize test.
        let el = self.start.elapsed().as_secs_f32();
        if self.run_secs.is_some() {
            if self.resize_phase == 0 && el > 4.0 {
                window.resize(size(px(1100.), px(700.)));
                self.resize_phase = 1;
            } else if self.resize_phase == 1 && el > 6.0 {
                window.resize(size(px(1440.), px(900.)));
                self.resize_phase = 2;
            }
        }
        if let Some(rs) = self.run_secs {
            if el > rs && !self.quitting {
                self.quitting = true;
                self.summary();
                cx.quit();
            }
        }
    }

    fn summary(&self) {
        let mut v = self.stats.intervals_ms.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let pct = |p: f32| v.get(((v.len() as f32 - 1.0) * p) as usize).copied().unwrap_or(0.0);
        let mean = v.iter().sum::<f32>() / v.len().max(1) as f32;
        let mut g = self.stats.gpu_cpu_ms.clone();
        g.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let gp = |p: f32| g.get(((g.len() as f32 - 1.0) * p) as usize).copied().unwrap_or(0.0);
        eprintln!("==== SUMMARY mode={:?} triangles={} ====", self.mode, self.cube.triangles);
        eprintln!(
            "frames={} mean_interval={:.2}ms (fps {:.1}) p50={:.2} p95={:.2} p99={:.2} max={:.2}",
            v.len(),
            mean,
            1000.0 / mean,
            pct(0.5),
            pct(0.95),
            pct(0.99),
            pct(1.0)
        );
        eprintln!("wgpu render call (CPU wall, incl. wait in surface mode): p50={:.2}ms p95={:.2}ms max={:.2}ms", gp(0.5), gp(0.95), gp(1.0));
        eprintln!(
            "sizes_seen={:?} reconfigures={} nv12_reallocs={} drag_events={} scroll_events={} root_mouse_events={}",
            self.stats.sizes_seen,
            self.stats.reconfigures,
            self.nv12.as_ref().map(|n| n.reallocations).unwrap_or(0),
            self.stats.drag_events,
            self.stats.scroll_events
            , self.stats.root_mouse_events
        );
    }
}

impl Render for Viewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_gpu(window);
        self.tick_stats(window, cx);
        window.request_animation_frame();

        let (bg, panel, text, border) = if self.dark {
            (rgb(0x1e1e20), rgb(0x2a2a2d), rgb(0xf2f2f7), rgb(0x3a3a3c))
        } else {
            (rgb(0xf5f5f7), rgb(0xffffff), rgb(0x1d1d1f), rgb(0xd2d2d7))
        };
        let bounds_cell = self.bounds.clone();
        let content: AnyElement = match self.mode {
            Mode::Native => self.native.as_ref().unwrap().view.clone().into_any_element(),
            Mode::Surface => match &self.last_buffer {
                Some(gpui::SurfaceSource::Surface(pb)) => {
                    surface(pb.clone()).object_fit(ObjectFit::Fill).size_full().into_any_element()
                }
                _ => div().into_any_element(),
            },
        };
        let side = |title: &'static str, w: f32| {
            div()
                .w(px(w))
                .h_full()
                .bg(panel)
                .border_color(border)
                .border_1()
                .p_3()
                .text_color(text)
                .text_sm()
                .child(title)
                .children((1..=10).map(|i| div().py_1().child(format!("Item {i}"))))
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, _| this.stats.root_mouse_events += 1))
            .bg(bg)
            .child(
                div()
                    .h(px(44.))
                    .w_full()
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .bg(panel)
                    .border_b_1()
                    .border_color(border)
                    .text_color(text)
                    .children(["Sketch", "Extrude", "Revolve", "Fillet", "Chamfer", "Shell", "Hole", "Measure"].map(
                        |t| div().px_2().py_1().rounded_md().bg(bg).child(t),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .w_full()
                    .child(side("Browser", 240.))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h_full()
                            .child(content)
                            // Transparent input-catcher over the viewport. `occlude` keeps the
                            // mouse in GPUI (the native view gets nothing), so orbit drags are
                            // handled here and never leak to the sidebars.
                            .child(
                                div()
                                    .id("viewport-input")
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .occlude()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, e: &MouseDownEvent, _, _| this.drag_from = Some(e.position)),
                                    )
                                    .on_mouse_up(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseUpEvent, _, _| this.drag_from = None),
                                    )
                                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| {
                                        if e.pressed_button == Some(MouseButton::Left) {
                                            if let Some(from) = this.drag_from {
                                                let d = e.position - from;
                                                this.yaw += f32::from(d.x) * 0.01;
                                                this.pitch += f32::from(d.y) * 0.01;
                                                this.drag_from = Some(e.position);
                                                this.stats.drag_events += 1;
                                            }
                                        }
                                    }))
                                    .on_scroll_wheel(cx.listener(|this, _: &ScrollWheelEvent, _, _| {
                                        this.stats.scroll_events += 1;
                                    }))
                                    .child(
                                        canvas(move |b, _, _| bounds_cell.set(b), |_, _, _, _| {}).size_full(),
                                    ),
                            )
                            // A GPUI element drawn on top of the viewport (composition check).
                            .child(
                                div()
                                    .absolute()
                                    .top_3()
                                    .right_3()
                                    .px_3()
                                    .py_1()
                                    .rounded_lg()
                                    .bg(panel)
                                    .border_1()
                                    .border_color(border)
                                    .text_color(text)
                                    .text_sm()
                                    .child(format!("GPUI overlay · {:?}", self.mode)),
                            ),
                    )
                    .child(side("Inspector", 280.)),
            )
    }
}

fn main() {
    let mode = match std::env::var("MODE").as_deref() {
        Ok("native") => Mode::Native,
        _ => Mode::Surface,
    };
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            move |window, cx| cx.new(|cx| Viewport::new(mode, window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
