//! The wgpu 31 viewport, hosted in GPUI through `NativeView` + `CAMetalLayer`
//! (mechanism (b) from task 1.3). Throwaway spike code.

use crate::renderer::CubeRenderer;
use gpui::{
    App, Bounds, Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    NativeView, ParentElement, Pixels, Point, Render, Styled, Window, canvas, div, prelude::*, px,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Instant;

struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn init_gpu() -> Gpu {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        flags: if std::env::var("WGPU_VALIDATION").as_deref() == Ok("0") {
            wgpu::InstanceFlags::empty()
        } else {
            wgpu::InstanceFlags::VALIDATION
        },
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

/// Tiny blocking executor (wgpu's Metal futures resolve immediately).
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

#[derive(Default)]
pub struct Stats {
    pub intervals_ms: Vec<f32>,
    window_intervals: Vec<f32>,
    last_frame: Option<Instant>,
    window_start: Option<Instant>,
    pub frames: u64,
    pub drag_events: u32,
}

pub struct Viewport {
    gpu: Gpu,
    cube: CubeRenderer,
    view: NativeView,
    _layer: Retained<AnyObject>,
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    configured: (u32, u32),
    bounds: Rc<Cell<Bounds<Pixels>>>,
    pub start: Instant,
    last_tick: Option<Instant>,
    /// Auto-rotation angle (radians), frozen by PAUSE=1.
    pub spin: f32,
    /// Orbit angles set by dragging.
    pub yaw: f32,
    pub pitch: f32,
    drag_from: Option<Point<Pixels>>,
    pub paused: bool,
    pub dark: bool,
    pub stats: Stats,
    first_present_logged: bool,
    process_start_ms: f64,
}

impl Viewport {
    pub fn new(dark: bool, process_start_ms: f64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let gpu = init_gpu();
        // SAFETY: plain AppKit/QuartzCore object creation on the main thread. The view becomes
        // layer-hosting (setLayer before setWantsLayer) so AppKit keeps the CAMetalLayer's frame
        // in sync with the view's frame, which GPUI owns.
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
        // SAFETY: `layer` is a live CAMetalLayer kept alive in `_layer` for the surface's lifetime.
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
        let cubes: u32 = std::env::var("CUBES").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let cube = CubeRenderer::new(&gpu.device, format, cubes);
        eprintln!("viewport: adapter={:?} triangles={} wgpu=31 (NativeView + CAMetalLayer)", gpu.adapter.get_info().name, cube.triangles);
        let mut this = Self {
            gpu,
            cube,
            view: native_view,
            _layer: layer,
            surface,
            format,
            configured: (0, 0),
            bounds: Rc::new(Cell::new(Bounds::default())),
            start: Instant::now(),
            last_tick: None,
            spin: 0.6,
            yaw: 0.0,
            pitch: 0.0,
            drag_from: None,
            paused: std::env::var("PAUSE").as_deref() == Ok("1"),
            dark,
            stats: Stats::default(),
            first_present_logged: false,
            process_start_ms,
        };
        this.set_dark(dark, cx);
        this
    }

    pub fn set_dark(&mut self, dark: bool, cx: &mut App) {
        self.dark = dark;
        let (top, _) = self.bg_colors();
        self.view.set_background(gpui::rgb(top), cx);
    }

    /// Background gradient (top, bottom) in sRGB hex.
    fn bg_colors(&self) -> (u32, u32) {
        if self.dark { (0x2a2b2f, 0x1b1c1f) } else { (0xf7f8fa, 0xdfe3e9) }
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    fn render_gpu(&mut self, window: &Window) {
        let b = self.bounds.get();
        let scale = window.scale_factor();
        let w = (f32::from(b.size.width) * scale).round() as u32;
        let h = (f32::from(b.size.height) * scale).round() as u32;
        if w < 2 || h < 2 {
            return;
        }
        if self.configured != (w, h) {
            self.surface.configure(
                &self.gpu.device,
                &wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format: self.format,
                    width: w,
                    height: h,
                    present_mode: wgpu::PresentMode::Fifo,
                    desired_maximum_frame_latency: 2,
                    alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                    view_formats: vec![],
                    color_space: Default::default(),
                },
            );
            self.configured = (w, h);
        }
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                self.configured = (0, 0);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let (top, bottom) = self.bg_colors();
        self.cube.encode(
            &self.gpu.device, &self.gpu.queue, &mut enc, &view, w, h, self.spin, self.yaw, self.pitch,
            top, bottom, self.dark,
        );
        self.gpu.queue.submit([enc.finish()]);
        self.gpu.queue.present(frame);
        self.stats.frames += 1;
        if !self.first_present_logged {
            self.first_present_logged = true;
            let now = crate::now_unix_ms();
            println!("FIRST_PRESENT_MS={:.1}", now - self.process_start_ms);
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last_tick {
            let dt = (now - last).as_secs_f32().min(0.1);
            if !self.paused {
                self.spin += dt * 0.6;
            }
        }
        self.last_tick = Some(now);
        if let Some(last) = self.stats.last_frame {
            let ms = (now - last).as_secs_f32() * 1000.0;
            self.stats.window_intervals.push(ms);
            if self.start.elapsed().as_secs_f32() > 1.0 {
                self.stats.intervals_ms.push(ms);
            }
        }
        self.stats.last_frame = Some(now);
        let ws = *self.stats.window_start.get_or_insert(now);
        if (now - ws).as_secs_f32() >= 2.0 {
            let v = &mut self.stats.window_intervals;
            let n = v.len();
            let fps = n as f32 / (now - ws).as_secs_f32();
            v.sort_by(|a, b| a.total_cmp(b));
            let p = |q: f32| v.get(((n.max(1) - 1) as f32 * q) as usize).copied().unwrap_or(0.0);
            eprintln!(
                "[{:5.1}s] fps={:5.1} frame_ms p50={:.2} p95={:.2} frames={} paused={}",
                self.start.elapsed().as_secs_f32(), fps, p(0.5), p(0.95), n, self.paused
            );
            v.clear();
            self.stats.window_start = Some(now);
        }
    }

    pub fn summary(&self) -> String {
        let mut v = self.stats.intervals_ms.clone();
        v.sort_by(|a, b| a.total_cmp(b));
        let n = v.len().max(1);
        let p = |q: f32| v.get(((n - 1) as f32 * q) as usize).copied().unwrap_or(0.0);
        let mean = v.iter().sum::<f32>() / n as f32;
        format!(
            "frames={} fps_mean={:.1} frame_ms p50={:.2} p95={:.2} p99={:.2} max={:.2} drag_events={}",
            v.len(), if mean > 0.0 { 1000.0 / mean } else { 0.0 }, p(0.5), p(0.95), p(0.99), p(1.0), self.stats.drag_events
        )
    }
}

impl Render for Viewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick();
        self.render_gpu(window);
        // Redraw on demand: keep animating only while spinning or dragging.
        if !self.paused || self.drag_from.is_some() {
            window.request_animation_frame();
        }
        let bounds_cell = self.bounds.clone();
        div()
            .relative()
            .size_full()
            .child(self.view.clone())
            // Transparent input catcher over the native view. `occlude` keeps the mouse in GPUI,
            // so orbit drags are handled here and never leak into the side panels.
            .child(
                div()
                    .id("viewport-input")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .cursor_grab()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, _, cx| {
                            this.drag_from = Some(e.position);
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| {
                            this.drag_from = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            if let Some(from) = this.drag_from {
                                let d = e.position - from;
                                this.yaw += f32::from(d.x) * 0.008;
                                this.pitch = (this.pitch + f32::from(d.y) * 0.008).clamp(-1.4, 1.4);
                                this.drag_from = Some(e.position);
                                this.stats.drag_events += 1;
                                cx.notify();
                            }
                        }
                    }))
                    .child(canvas(move |b, _, _| bounds_cell.set(b), |_, _, _, _| {}).size_full()),
            )
            .child(
                // A GPUI overlay drawn over the native viewport (composition check).
                div()
                    .absolute()
                    .top(px(12.))
                    .left(px(12.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .text_size(px(11.))
                    .bg(if self.dark { gpui::rgba(0x00000055) } else { gpui::rgba(0xffffff99) })
                    .text_color(if self.dark { gpui::rgb(0xc7c7cc) } else { gpui::rgb(0x6e6e73) })
                    .child("Perspective"),
            )
    }
}
