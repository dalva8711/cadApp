//! The windowed viewport: one render thread per viewport (ADR 0002, "Threading model").
//!
//! The thread owns the wgpu `Device`, `Queue`, `Surface`, the pipelines and the GPU meshes. The
//! shell talks to it with plain [`Command`] messages over a `std::sync::mpsc` channel and hears
//! back through a `Send` callback ([`RenderEvent`]), a pick reply channel, and a few atomics. No
//! `GPUI` or `AppKit` type appears in this API: the shell hands over a raw `CAMetalLayer` pointer.
//!
//! Idle means zero frames. The thread blocks on the channel unless the camera is auto-rotating or
//! a command made the picture dirty, and presents with `PresentMode::Fifo`, so vsync pacing
//! happens here and never on the UI thread.

use crate::camera::Camera;
use crate::error::RenderError;
use crate::gpu::{ErrorSink, Gpu};
use crate::mesh_renderer::{Frame, MeshRenderer};
use crate::scene::{PickHit, SceneMeshes};
use crate::stats::FrameStats;
use crate::theme::Theme;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Auto-rotation speed, radians per second.
const SPIN_RAD_PER_SEC: f32 = 0.6;
/// Intervals before this many seconds of rendering are warm-up and excluded from the summary.
const WARMUP: Duration = Duration::from_secs(1);
/// How often a [`RenderEvent::Stats`] is emitted while rendering continuously.
const STATS_WINDOW: Duration = Duration::from_secs(2);
/// Cap on stored intervals for the end-of-run summary (about 20 minutes at 120 Hz).
const MAX_SAMPLES: usize = 150_000;

/// Camera edits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CameraCommand {
    /// Orbit by radians.
    Orbit {
        /// Change in yaw.
        dyaw: f32,
        /// Change in pitch.
        dpitch: f32,
    },
    /// Dolly by a multiplicative factor (below 1 is closer).
    Zoom(f32),
    /// Pan by fractions of the view height.
    Pan {
        /// Rightward drag.
        dx: f32,
        /// Upward drag.
        dy: f32,
    },
    /// Replace the camera.
    Set(Camera),
    /// Start or stop the slow auto-rotation.
    AutoRotate(bool),
    /// Re-aim at the scene's bounding sphere.
    Reframe,
}

/// Messages from the shell to the render thread.
pub enum Command {
    /// The viewport's size in device pixels and its backing scale.
    Resize {
        /// Width in device pixels.
        width_px: u32,
        /// Height in device pixels.
        height_px: u32,
        /// Backing scale factor (device pixels per point).
        scale: f32,
    },
    /// Edit the camera.
    Camera(CameraCommand),
    /// Replace the scene. The first non-empty scene also frames the camera.
    SetScene(Arc<SceneMeshes>),
    /// Change the appearance.
    Theme(Theme),
    /// Reduce Motion on or off. While on, the auto-orbit does not run (design-system.md
    /// section 7); the setting is the shell's, the renderer never reads the OS.
    ReduceMotion(bool),
    /// Pick the nearest surface under the device-pixel position `(x, y)` (origin top-left).
    Pick {
        /// X in device pixels.
        x: f32,
        /// Y in device pixels.
        y: f32,
        /// Receives the result (`None` for a miss).
        reply: Sender<Option<PickHit>>,
    },
    /// Stop the thread. [`ViewportHandle`] sends this on drop.
    Shutdown,
}

/// Notifications from the render thread. Delivered on the render thread, so a callback must be
/// quick and only post to its own executor.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderEvent {
    /// The first frame reached the screen.
    FirstPresent,
    /// Frame statistics for the last window of continuous rendering.
    Stats(FrameStats),
    /// A wgpu validation error, or a scene that was rejected.
    Error(String),
}

/// Receiver of [`RenderEvent`]s.
pub type EventSink = Arc<dyn Fn(RenderEvent) + Send + Sync>;

/// Starting state of a viewport.
#[derive(Clone)]
pub struct ViewportConfig {
    /// Initial appearance.
    pub theme: Theme,
    /// Whether the camera starts auto-rotating.
    pub auto_rotate: bool,
    /// Whether Reduce Motion is on from the start (the auto-orbit stays off while it is).
    pub reduce_motion: bool,
    /// Optional event callback.
    pub on_event: Option<EventSink>,
}

/// State the thread publishes for the shell to read without a round trip.
#[derive(Default)]
struct Shared {
    frames: AtomicU64,
    yaw_bits: AtomicU32,
    pitch_bits: AtomicU32,
    distance_bits: AtomicU32,
    target_bits: [AtomicU32; 3],
    errors: AtomicU64,
    /// Last presented size: width in the high 32 bits, height in the low 32 bits.
    size: AtomicU64,
    /// The newest size the shell asked for, packed like `size`; 0 until the first `Resize`.
    /// Written synchronously by [`ViewportSender::send`] on the UI thread, ahead of the channel,
    /// so the render thread can tell that a frame it is about to present is already stale.
    latest_size: AtomicU64,
    /// `Resize` commands posted but not yet applied by the render thread. Incremented in
    /// [`ViewportSender::send`], decremented in `RenderThread::apply`.
    pending_resizes: AtomicU32,
    /// Frames dropped instead of presented because a newer `Resize` was already pending.
    stale_dropped: AtomicU64,
    /// Frames presented although their size differed from the newest requested size (the drop
    /// cap was hit). The primary live-resize metric: it must stay 0 in normal use.
    stale_presented: AtomicU64,
    /// Frames in which the auto-orbit advanced the camera. Stays 0 under Reduce Motion.
    orbit_frames: AtomicU64,
    /// The clear color of the last presented frame (`0x00RRGGBB`), and bit 24 set if that
    /// frame used the dark theme. Written before `frames` is bumped (Release).
    presented_theme: AtomicU32,
}

/// The auto-orbit's inputs and rules, shared by the render thread and its tests: which commands
/// change them, whether the orbit may run, and the per-frame step with its counter.
#[derive(Clone, Copy, Debug, Default)]
struct MotionState {
    auto_rotate: bool,
    reduce_motion: bool,
}

impl MotionState {
    /// Absorb a command (only `AutoRotate` and `ReduceMotion` matter here).
    fn apply(&mut self, command: &Command) {
        match command {
            Command::ReduceMotion(on) => self.reduce_motion = *on,
            Command::Camera(CameraCommand::AutoRotate(on)) => self.auto_rotate = *on,
            _ => {}
        }
    }

    /// Whether the slow auto-orbit may run: asked for, not suppressed by Reduce Motion, and
    /// there is a surface to draw into.
    fn active(self, can_render: bool) -> bool {
        self.auto_rotate && !self.reduce_motion && can_render
    }

    /// Per-frame orbit step. Advances the camera (and bumps `orbit_frames`) only when the orbit
    /// is active and a previous tick exists; keeps `last_tick` only while active.
    fn step(
        self,
        camera: &mut Camera,
        can_render: bool,
        last_tick: &mut Option<Instant>,
        now: Instant,
        orbit_frames: &AtomicU64,
    ) {
        if self.active(can_render) {
            if let Some(last) = *last_tick {
                let dt = (now - last).as_secs_f32().min(0.1);
                camera.orbit(dt * SPIN_RAD_PER_SEC, 0.0);
                orbit_frames.fetch_add(1, Ordering::Relaxed);
            }
            *last_tick = Some(now);
        } else {
            *last_tick = None;
        }
    }
}

fn unpack_theme(v: u32) -> ([u8; 3], bool) {
    let [flags, r, g, b] = v.to_be_bytes();
    ([r, g, b], flags != 0)
}

/// Packs a theme into the value [`Shared::presented_theme`] holds.
fn pack_theme(theme: Theme) -> u32 {
    let [r, g, b] = theme.clear;
    (u32::from(theme.dark) << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

/// A frame is dropped and redrawn at most this many times in a row; then it is presented anyway
/// (and counted in `stale_presented`) so a flood of resizes can never starve presentation.
const MAX_CONSECUTIVE_DROPS: u32 = 2;

/// Whether a rendered frame is stale: a `Resize` for a different size has been requested
/// (`latest`, packed; 0 means none yet).
fn is_stale(frame: (u32, u32), latest: u64) -> bool {
    latest != 0 && latest != pack(frame)
}

/// Whether to drop a finished frame instead of presenting it. Only while a `Resize` that will
/// change the size is still waiting in the channel (`pending > 0`), and never more than
/// [`MAX_CONSECUTIVE_DROPS`] times in a row.
fn should_drop(frame: (u32, u32), latest: u64, pending: u32, consecutive_drops: u32) -> bool {
    is_stale(frame, latest) && pending > 0 && consecutive_drops < MAX_CONSECUTIVE_DROPS
}

fn pack(size: (u32, u32)) -> u64 {
    (u64::from(size.0) << 32) | u64::from(size.1)
}

/// A cloneable, `Send` way to post [`Command`]s, for use from UI callbacks.
///
/// Stale-frame detection assumes a single producer of `Resize` commands (the UI thread's resize
/// reporter): "the newest requested size" is the last one stored, so two threads posting
/// different sizes concurrently would make that ambiguous (frames would still be correct, but
/// could be dropped or counted stale needlessly).
#[derive(Clone)]
pub struct ViewportSender(Sender<Command>, Arc<Shared>);

impl ViewportSender {
    /// Post a command. A stopped render thread is ignored: there is nothing left to tell.
    pub fn send(&self, command: Command) {
        if let Command::Resize {
            width_px,
            height_px,
            ..
        } = &command
        {
            self.1.pending_resizes.fetch_add(1, Ordering::AcqRel);
            self.1
                .latest_size
                .store(pack((*width_px, *height_px)), Ordering::Release);
        }
        let _ = self.0.send(command);
    }
}

/// Owner of the render thread. Dropping it (or calling [`ViewportHandle::shutdown`]) stops and
/// joins the thread, which destroys the surface.
pub struct ViewportHandle {
    sender: ViewportSender,
    join: Option<JoinHandle<FrameStats>>,
    shared: Arc<Shared>,
}

impl ViewportHandle {
    /// Start a render thread that draws into `layer`.
    ///
    /// Blocks until the GPU, surface and pipeline exist (or fail), so a headless machine reports
    /// [`RenderError::NoAdapter`] here instead of on a background thread.
    ///
    /// # Safety
    /// - `layer` must point to a live `CAMetalLayer`.
    /// - The layer, and the `NSView` that retains it, must stay alive **until this handle is
    ///   dropped or [`ViewportHandle::shutdown`] has returned**. The render thread owns a
    ///   `wgpu::Surface` that refers to the layer, and joining the thread is what destroys the
    ///   surface. The caller must therefore drop the handle **before** releasing the view.
    /// - Only one surface may be created for a layer at a time.
    ///
    /// # Errors
    /// [`RenderError::NoAdapter`], [`RenderError::Device`], [`RenderError::Surface`] or
    /// [`RenderError::Thread`].
    #[cfg(target_os = "macos")]
    pub unsafe fn spawn_on_metal_layer(
        layer: NonNull<c_void>,
        config: ViewportConfig,
    ) -> Result<Self, RenderError> {
        /// Carries the layer pointer to the render thread.
        struct LayerPtr(NonNull<c_void>);
        // SAFETY: the pointer is only dereferenced by wgpu/Metal on the render thread, and
        // `CAMetalLayer` may be used from any thread for drawable acquisition. The caller of
        // `spawn_on_metal_layer` guarantees the layer outlives the thread (see its `# Safety`).
        unsafe impl Send for LayerPtr {}

        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let thread_shared = shared.clone();
        let layer = LayerPtr(layer);
        let join = std::thread::Builder::new()
            .name("cad-render".into())
            .spawn(move || {
                let layer = layer;
                // SAFETY: forwarded from the caller's `# Safety` contract: the layer is live and
                // outlives this thread, because the handle joins this thread before the caller may
                // release the view.
                match unsafe { RenderThread::init(layer.0, &config, thread_shared) } {
                    Ok(state) => {
                        let _ = ready_tx.send(Ok(()));
                        state.run(&rx)
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        FrameStats::default()
                    }
                }
            })
            .map_err(|e| RenderError::Thread(e.to_string()))?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                sender: ViewportSender(tx, shared.clone()),
                join: Some(join),
                shared,
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = join.join();
                Err(RenderError::Thread(
                    "render thread exited during startup".into(),
                ))
            }
        }
    }

    /// A cloneable sender for UI callbacks.
    #[must_use]
    pub fn sender(&self) -> ViewportSender {
        self.sender.clone()
    }

    /// Post a command.
    pub fn send(&self, command: Command) {
        self.sender.send(command);
    }

    /// Frames presented so far. Stays constant while the viewport is idle.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// The camera's current `(yaw, pitch)` in radians, as of the last rendered frame.
    #[must_use]
    pub fn camera_angles(&self) -> (f32, f32) {
        (
            f32::from_bits(self.shared.yaw_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.shared.pitch_bits.load(Ordering::Relaxed)),
        )
    }

    /// The camera's eye-to-target distance in millimeters, as of the last rendered frame.
    #[must_use]
    pub fn camera_distance(&self) -> f32 {
        f32::from_bits(self.shared.distance_bits.load(Ordering::Relaxed))
    }

    /// The camera's target point in millimeters, as of the last rendered frame. The three
    /// components are separate atomics, so a read racing a frame can mix consecutive frames.
    #[must_use]
    pub fn camera_target(&self) -> [f32; 3] {
        [0, 1, 2].map(|i| f32::from_bits(self.shared.target_bits[i].load(Ordering::Relaxed)))
    }

    /// The size, in device pixels, of the last presented frame (`(0, 0)` before the first).
    #[must_use]
    pub fn presented_size(&self) -> (u32, u32) {
        let packed = self.shared.size.load(Ordering::Relaxed);
        #[allow(clippy::cast_possible_truncation)]
        ((packed >> 32) as u32, packed as u32)
    }

    /// Frames the render thread discarded, not presented, because a newer `Resize` had already
    /// been posted (they would have shown at a stale size).
    #[must_use]
    pub fn stale_frames_dropped(&self) -> u64 {
        self.shared.stale_dropped.load(Ordering::Relaxed)
    }

    /// Frames presented at a size other than the newest requested one. Should stay 0.
    #[must_use]
    pub fn stale_frames_presented(&self) -> u64 {
        self.shared.stale_presented.load(Ordering::Relaxed)
    }

    /// Frames in which the auto-orbit moved the camera. 0 while Reduce Motion is on.
    #[must_use]
    pub fn orbit_frames(&self) -> u64 {
        self.shared.orbit_frames.load(Ordering::Relaxed)
    }

    /// The clear color (sRGB) and dark flag of the last presented frame: what the renderer
    /// really drew with, as opposed to what the shell last asked for. `None` before the first
    /// frame.
    #[must_use]
    pub fn presented_theme(&self) -> Option<([u8; 3], bool)> {
        if self.frames() == 0 {
            return None;
        }
        Some(unpack_theme(
            self.shared.presented_theme.load(Ordering::Relaxed),
        ))
    }

    /// Wgpu validation errors seen so far.
    #[must_use]
    pub fn validation_errors(&self) -> u64 {
        self.shared.errors.load(Ordering::Relaxed)
    }

    /// Stop and join the render thread, destroying the surface, and return the whole-run frame
    /// statistics (warm-up excluded).
    #[must_use]
    pub fn shutdown(mut self) -> FrameStats {
        self.stop()
    }

    fn stop(&mut self) -> FrameStats {
        self.sender.send(Command::Shutdown);
        self.join
            .take()
            .and_then(|j| j.join().ok())
            .unwrap_or_default()
    }
}

impl Drop for ViewportHandle {
    fn drop(&mut self) {
        if self.join.is_some() {
            self.stop();
        }
    }
}

/// Everything the render thread owns.
#[allow(clippy::struct_excessive_bools)] // independent state flags
struct RenderThread {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    renderer: MeshRenderer,
    camera: Camera,
    theme: Theme,
    scene: Arc<SceneMeshes>,
    size: (u32, u32),
    configured: (u32, u32),
    motion: MotionState,
    dirty: bool,
    /// The last frame attempt found the surface occluded or timed out (see [`SURFACE_RETRY`]).
    surface_unavailable: bool,
    last_tick: Option<Instant>,
    started: Instant,
    last_present: Option<Instant>,
    window: Vec<f32>,
    window_start: Option<Instant>,
    samples: Vec<f32>,
    first_present: bool,
    /// Frames dropped in a row because a newer `Resize` was pending.
    consecutive_drops: u32,
    on_event: Option<EventSink>,
    shared: Arc<Shared>,
}

impl RenderThread {
    /// # Safety
    /// `layer` must be a live `CAMetalLayer` that outlives the returned value.
    #[cfg(target_os = "macos")]
    unsafe fn init(
        layer: NonNull<c_void>,
        config: &ViewportConfig,
        shared: Arc<Shared>,
    ) -> Result<Self, RenderError> {
        let sink = config.on_event.clone();
        let err_shared = shared.clone();
        let on_error: ErrorSink = Arc::new(move |msg: String| {
            err_shared.errors.fetch_add(1, Ordering::Relaxed);
            eprintln!("WGPU VALIDATION ERROR: {msg}");
            if let Some(s) = &sink {
                s(RenderEvent::Error(msg));
            }
        });
        let gpu = Gpu::new(on_error)?;
        // SAFETY: the caller guarantees `layer` is a live CAMetalLayer that outlives this
        // `RenderThread` (and so the surface): the handle that owns the thread joins it, dropping
        // the surface, before the caller releases the view that retains the layer.
        let surface = unsafe {
            gpu.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                    layer.as_ptr(),
                ))
        }
        .map_err(|e| RenderError::Surface(e.to_string()))?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| *f == wgpu::TextureFormat::Bgra8UnormSrgb)
            .or_else(|| {
                caps.formats
                    .iter()
                    .copied()
                    .find(|f| *f == wgpu::TextureFormat::Rgba8UnormSrgb)
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| RenderError::Surface("surface reports no formats".into()))?;
        let renderer = MeshRenderer::new(&gpu.device, format);
        Ok(Self {
            gpu,
            surface,
            format,
            renderer,
            camera: Camera::default(),
            theme: config.theme,
            scene: Arc::new(SceneMeshes::default()),
            size: (0, 0),
            configured: (0, 0),
            motion: MotionState {
                auto_rotate: config.auto_rotate,
                reduce_motion: config.reduce_motion,
            },
            dirty: false,
            surface_unavailable: false,
            last_tick: None,
            started: Instant::now(),
            last_present: None,
            window: Vec::new(),
            window_start: None,
            samples: Vec::new(),
            first_present: false,
            consecutive_drops: 0,
            on_event: config.on_event.clone(),
            shared,
        })
    }

    fn emit(&self, event: RenderEvent) {
        if let Some(sink) = &self.on_event {
            sink(event);
        }
    }

    fn can_render(&self) -> bool {
        self.size.0 >= 2 && self.size.1 >= 2
    }

    fn animating(&self) -> bool {
        self.motion.active(self.can_render())
    }

    fn run(mut self, rx: &Receiver<Command>) -> FrameStats {
        run_loop(&mut self, rx);
        self.summary()
    }

    /// Apply one command. Returns `false` on [`Command::Shutdown`].
    fn apply(&mut self, command: Command) -> bool {
        self.motion.apply(&command);
        match command {
            Command::Shutdown => return false,
            Command::Resize {
                width_px,
                height_px,
                ..
            } => {
                self.shared
                    .pending_resizes
                    .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
                    .ok();
                self.size = (width_px, height_px);
                self.dirty = true;
            }
            Command::Camera(c) => {
                self.apply_camera(c);
                self.dirty = true;
            }
            Command::SetScene(scene) => {
                let first = self.scene.bodies.is_empty();
                match self.renderer.set_scene(&self.gpu.device, &scene) {
                    Ok(()) => {
                        self.scene = scene;
                        if first {
                            self.reframe();
                        }
                    }
                    Err(e) => self.emit(RenderEvent::Error(e.to_string())),
                }
                self.dirty = true;
            }
            Command::Theme(theme) => {
                self.theme = theme;
                self.dirty = true;
            }
            Command::ReduceMotion(_) => {
                // Absorbed by `MotionState::apply` above. The next frame redraws; with the orbit
                // off it also clears `last_tick`, so a later restart does not jump by the time
                // spent paused.
                self.dirty = true;
            }
            Command::Pick { x, y, reply } => {
                let hit = self
                    .camera
                    .pixel_ray(x, y, self.size.0, self.size.1)
                    .and_then(|ray| self.scene.pick(&ray));
                let _ = reply.send(hit);
            }
        }
        true
    }

    fn apply_camera(&mut self, c: CameraCommand) {
        match c {
            CameraCommand::Orbit { dyaw, dpitch } => self.camera.orbit(dyaw, dpitch),
            CameraCommand::Zoom(f) => self.camera.zoom(f),
            CameraCommand::Pan { dx, dy } => self.camera.pan(dx, dy),
            CameraCommand::Set(cam) => self.camera = cam.sanitized(),
            // Absorbed by `MotionState::apply` in `RenderThread::apply`.
            CameraCommand::AutoRotate(_) => {}
            CameraCommand::Reframe => self.reframe(),
        }
    }

    fn reframe(&mut self) {
        if let Some((center, radius)) = self.scene.bounding_sphere() {
            self.camera.frame_sphere(center, radius, 1.0);
        }
    }

    fn configure(&mut self) {
        let (width, height) = self.size;
        self.surface.configure(
            &self.gpu.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                width,
                height,
                present_mode: wgpu::PresentMode::Fifo,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                view_formats: vec![],
                color_space: wgpu::SurfaceColorSpace::default(),
            },
        );
        self.configured = self.size;
    }

    fn frame(&mut self) {
        if !self.can_render() {
            self.dirty = false;
            return;
        }
        let now = Instant::now();
        self.motion.step(
            &mut self.camera,
            true,
            &mut self.last_tick,
            now,
            &self.shared.orbit_frames,
        );
        if self.configured != self.size {
            self.configure();
        }
        self.surface_unavailable = false;
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                self.configured = (0, 0);
                f
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.configured = (0, 0);
                std::thread::sleep(Duration::from_millis(2));
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                // Keep `dirty` so the frame is drawn once visible again, but let the loop back
                // off to `SURFACE_RETRY` instead of spinning (review N1).
                self.surface_unavailable = true;
                return;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.dirty = false;
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let result = self.renderer.encode(
            &self.gpu.device,
            &self.gpu.queue,
            &mut encoder,
            &Frame {
                target: &view,
                size: self.size,
                camera: &self.camera,
                theme: &self.theme,
            },
        );
        if let Err(e) = result {
            self.emit(RenderEvent::Error(e.to_string()));
            self.dirty = false;
            return;
        }
        // The shell may have resized since this frame's size was chosen (the `Resize` is still in
        // the channel). Presenting it would show one frame at the wrong size, stretched by the
        // compositor, so drop it and render again at the new size (ADR 0002, live resize).
        let latest = self.shared.latest_size.load(Ordering::Acquire);
        let pending = self.shared.pending_resizes.load(Ordering::Acquire);
        if should_drop(self.size, latest, pending, self.consecutive_drops) {
            drop(frame);
            self.consecutive_drops += 1;
            self.shared.stale_dropped.fetch_add(1, Ordering::Relaxed);
            self.dirty = true;
            return;
        }
        if is_stale(self.size, latest) {
            self.shared.stale_presented.fetch_add(1, Ordering::Relaxed);
        }
        self.consecutive_drops = 0;
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);
        self.dirty = false;
        self.after_present(now);
    }

    fn after_present(&mut self, now: Instant) {
        // Size first, then the counter with Release: a reader that sees the new frame count
        // (Acquire) also sees that frame's size.
        self.shared.size.store(
            (u64::from(self.size.0) << 32) | u64::from(self.size.1),
            Ordering::Relaxed,
        );
        self.shared
            .presented_theme
            .store(pack_theme(self.theme), Ordering::Relaxed);
        self.shared.frames.fetch_add(1, Ordering::Release);
        self.shared
            .yaw_bits
            .store(self.camera.yaw.to_bits(), Ordering::Relaxed);
        self.shared
            .pitch_bits
            .store(self.camera.pitch.to_bits(), Ordering::Relaxed);
        self.shared
            .distance_bits
            .store(self.camera.distance.to_bits(), Ordering::Relaxed);
        for (slot, v) in self.shared.target_bits.iter().zip(self.camera.target) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
        if !self.first_present {
            self.first_present = true;
            self.emit(RenderEvent::FirstPresent);
        }
        // Intervals only count while rendering continuously.
        if let Some(last) = self.last_present.filter(|_| self.animating()) {
            let ms = (now - last).as_secs_f32() * 1000.0;
            self.window.push(ms);
            if self.started.elapsed() > WARMUP && self.samples.len() < MAX_SAMPLES {
                self.samples.push(ms);
            }
        }
        self.last_present = Some(now);
        let start = *self.window_start.get_or_insert(now);
        if now - start >= STATS_WINDOW {
            if !self.window.is_empty() {
                self.emit(RenderEvent::Stats(FrameStats::from_intervals(&self.window)));
            }
            self.window.clear();
            self.window_start = Some(now);
        }
    }

    fn summary(&self) -> FrameStats {
        FrameStats::from_intervals(&self.samples)
    }
}

/// How long the render thread sleeps between retries while the surface is unavailable
/// (`Occluded` or `Timeout`). About 10 wakeups per second instead of a hot poll (review N1).
/// Worst case, the first frame after the window is unoccluded waits up to this long (~100 ms)
/// unless a command arrives sooner.
const SURFACE_RETRY: Duration = Duration::from_millis(100);

/// The state machine the command loop drives. [`RenderThread`] is the real one; tests use a fake
/// that simulates an occluded surface.
trait LoopDriver {
    /// Apply one command. `false` means shut down.
    fn apply(&mut self, command: Command) -> bool;
    fn animating(&self) -> bool;
    fn dirty(&self) -> bool;
    /// The last frame found the surface unavailable; retry slowly, never in a hot loop.
    fn surface_unavailable(&self) -> bool;
    /// Called before blocking with nothing to do.
    fn going_idle(&mut self);
    fn frame(&mut self);
}

impl LoopDriver for RenderThread {
    fn apply(&mut self, command: Command) -> bool {
        RenderThread::apply(self, command)
    }
    fn animating(&self) -> bool {
        RenderThread::animating(self)
    }
    fn dirty(&self) -> bool {
        self.dirty
    }
    fn surface_unavailable(&self) -> bool {
        self.surface_unavailable
    }
    fn going_idle(&mut self) {
        self.last_tick = None;
        self.last_present = None;
    }
    fn frame(&mut self) {
        RenderThread::frame(self);
    }
}

fn run_loop<D: LoopDriver>(d: &mut D, rx: &Receiver<Command>) {
    'outer: loop {
        let first = if d.surface_unavailable() && (d.animating() || d.dirty()) {
            // Occluded or timed out: wait for a command, but wake at most ~10x/s to retry.
            match rx.recv_timeout(SURFACE_RETRY) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else if d.animating() || d.dirty() {
            match rx.try_recv() {
                Ok(c) => Some(c),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        } else {
            // Idle: no animation and nothing changed. Sleep until the shell says something.
            d.going_idle();
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        };
        let mut next = first;
        while let Some(command) = next {
            if !d.apply(command) {
                break 'outer;
            }
            next = rx.try_recv().ok();
        }
        if d.animating() || d.dirty() {
            d.frame();
        }
    }
}

/// Convenience for callers that want to collect events, mainly tests.
#[must_use]
pub fn collecting_sink() -> (EventSink, Arc<Mutex<Vec<RenderEvent>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink_log = log.clone();
    let sink: EventSink = Arc::new(move |e| {
        if let Ok(mut v) = sink_log.lock() {
            v.push(e);
        }
    });
    (sink, log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduce_motion_stops_the_auto_orbit() {
        let m = |auto_rotate, reduce_motion| MotionState {
            auto_rotate,
            reduce_motion,
        };
        assert!(m(true, false).active(true));
        assert!(!m(true, true).active(true), "Reduce Motion wins");
        assert!(!m(false, false).active(true));
        assert!(!m(true, false).active(false), "no surface, no orbit");

        // Commands drive the state: deleting the `ReduceMotion` arm of `apply` fails here.
        let mut s = MotionState::default();
        s.apply(&Command::Camera(CameraCommand::AutoRotate(true)));
        assert!(s.active(true));
        s.apply(&Command::ReduceMotion(true));
        assert!(!s.active(true));
        s.apply(&Command::ReduceMotion(false));
        assert!(s.active(true));
    }

    #[test]
    fn presented_theme_round_trips() {
        for t in [Theme::LIGHT, Theme::DARK] {
            assert_eq!(unpack_theme(pack_theme(t)), (t.clear, t.dark));
        }
        assert_ne!(pack_theme(Theme::LIGHT), pack_theme(Theme::DARK));
    }

    /// Drives the real command loop with the shared `MotionState`: under Reduce Motion
    /// an auto-rotating viewport goes idle after its one redraw (0 orbit frames); turning it off
    /// again resumes orbiting.
    struct OrbitDriver {
        motion: MotionState,
        camera: Camera,
        last_tick: Option<Instant>,
        orbit_frames: AtomicU64,
        dirty: bool,
        redraws: u32,
    }

    impl OrbitDriver {
        fn new() -> Self {
            Self {
                motion: MotionState::default(),
                camera: Camera::default(),
                last_tick: None,
                orbit_frames: AtomicU64::new(0),
                dirty: false,
                redraws: 0,
            }
        }
        fn orbit_frames(&self) -> u64 {
            self.orbit_frames.load(Ordering::Relaxed)
        }
    }

    impl LoopDriver for OrbitDriver {
        fn apply(&mut self, command: Command) -> bool {
            // The same absorption the render thread does.
            self.motion.apply(&command);
            if matches!(command, Command::Shutdown) {
                return false;
            }
            self.dirty = true;
            true
        }
        fn animating(&self) -> bool {
            self.motion.active(true)
        }
        fn dirty(&self) -> bool {
            self.dirty
        }
        fn surface_unavailable(&self) -> bool {
            false
        }
        fn going_idle(&mut self) {
            self.last_tick = None;
        }
        fn frame(&mut self) {
            self.dirty = false;
            self.redraws += 1;
            // The same step the render thread's `frame` runs.
            self.motion.step(
                &mut self.camera,
                true,
                &mut self.last_tick,
                Instant::now(),
                &self.orbit_frames,
            );
            std::thread::sleep(Duration::from_millis(2));
            // Stop the test after enough orbit frames instead of spinning forever.
            if self.orbit_frames() >= 5 {
                self.motion.auto_rotate = false;
            }
        }
    }

    #[test]
    fn loop_with_reduce_motion_renders_no_orbit_frames() {
        let (tx, rx) = mpsc::channel();
        tx.send(Command::ReduceMotion(true)).expect("send");
        tx.send(Command::Camera(CameraCommand::AutoRotate(true)))
            .expect("send");
        let sender = tx.clone();
        let mut d = OrbitDriver::new();
        // Shutdown arrives after the loop has processed both commands and gone idle.
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            sender.send(Command::Shutdown).expect("send");
        });
        run_loop(&mut d, &rx);
        t.join().expect("join");
        assert_eq!(d.orbit_frames(), 0);
        assert!(
            (d.camera.yaw - Camera::default().yaw).abs() < 1e-6,
            "camera must not move"
        );
        assert!(d.redraws <= 2, "idle after the redraws, got {}", d.redraws);

        // Without Reduce Motion the same commands orbit.
        let (tx, rx) = mpsc::channel();
        tx.send(Command::Camera(CameraCommand::AutoRotate(true)))
            .expect("send");
        let sender = tx.clone();
        let mut d = OrbitDriver::new();
        // Shutdown arrives after the loop has run the orbit frames and gone idle.
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            sender.send(Command::Shutdown).expect("send");
        });
        run_loop(&mut d, &rx);
        t.join().expect("join");
        assert!(d.orbit_frames() >= 5);
        assert!(
            (d.camera.yaw - Camera::default().yaw).abs() > 1e-6,
            "camera moved"
        );
    }

    /// Simulates an occluded surface: every frame attempt fails, `dirty` stays set.
    struct FakeOccluded {
        dirty: bool,
        unavailable: bool,
        frames_attempted: u32,
        commands: u32,
        idle_entries: u32,
    }

    impl LoopDriver for FakeOccluded {
        fn apply(&mut self, command: Command) -> bool {
            self.commands += 1;
            self.dirty = !matches!(command, Command::Shutdown);
            self.dirty
        }
        fn animating(&self) -> bool {
            false
        }
        fn dirty(&self) -> bool {
            self.dirty
        }
        fn surface_unavailable(&self) -> bool {
            self.unavailable
        }
        fn going_idle(&mut self) {
            self.idle_entries += 1;
        }
        fn frame(&mut self) {
            self.frames_attempted += 1;
            self.unavailable = true; // still occluded; `dirty` stays set
        }
    }

    #[test]
    fn occluded_theme_change_wakes_at_most_15_times_per_second() {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let mut d = FakeOccluded {
                dirty: false,
                unavailable: false,
                frames_attempted: 0,
                commands: 0,
                idle_entries: 0,
            };
            run_loop(&mut d, &rx);
            d
        });
        let t0 = Instant::now();
        tx.send(Command::Theme(crate::Theme::DARK)).expect("send");
        std::thread::sleep(Duration::from_millis(1000));
        tx.send(Command::Shutdown).expect("send");
        let d = handle.join().expect("join");
        let elapsed = t0.elapsed().as_secs_f64();
        // One wake for the command, then retries; Shutdown is the final wake.
        let per_second = f64::from(d.frames_attempted) / elapsed;
        eprintln!("occluded wakeups/s: {per_second}");
        assert!(per_second <= 15.0, "{per_second} wakeups/s while occluded");
        assert!(d.frames_attempted >= 2, "must keep retrying");
        assert_eq!(d.commands, 2);
    }

    #[test]
    fn idle_loop_blocks_without_waking() {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let mut d = FakeOccluded {
                dirty: false,
                unavailable: false,
                frames_attempted: 0,
                commands: 0,
                idle_entries: 0,
            };
            run_loop(&mut d, &rx);
            d
        });
        std::thread::sleep(Duration::from_millis(300));
        tx.send(Command::Shutdown).expect("send");
        let d = handle.join().expect("join");
        assert_eq!(d.frames_attempted, 0);
        assert_eq!(d.idle_entries, 1);
    }

    #[test]
    fn stale_only_when_a_different_size_was_requested() {
        assert!(!is_stale((100, 50), 0), "no Resize yet");
        assert!(!is_stale((100, 50), pack((100, 50))));
        assert!(is_stale((100, 50), pack((101, 50))));
        assert!(is_stale((100, 50), pack((100, 51))));
    }

    #[test]
    fn drops_only_with_a_pending_resize() {
        let latest = pack((200, 100));
        assert!(should_drop((100, 50), latest, 1, 0));
        // Nothing pending: dropping would loop forever, so present.
        assert!(!should_drop((100, 50), latest, 0, 0));
        // Not stale: present.
        assert!(!should_drop((200, 100), latest, 3, 0));
        assert!(!should_drop((100, 50), 0, 3, 0));
    }

    #[test]
    fn drops_are_capped() {
        let latest = pack((200, 100));
        assert!(should_drop((100, 50), latest, 5, MAX_CONSECUTIVE_DROPS - 1));
        assert!(!should_drop((100, 50), latest, 5, MAX_CONSECUTIVE_DROPS));
        assert!(!should_drop((100, 50), latest, 5, u32::MAX));
    }
}
