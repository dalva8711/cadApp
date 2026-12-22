//! The 3D viewport element: a native `CAMetalLayer` view rendered by `cad-render` on its own
//! thread, with a transparent GPUI input layer on top (ADR 0002, "Viewport integration").
//!
//! GPUI is asked for a frame only when the UI changes. Orbit drags go straight to the render
//! thread and never call `cx.notify()`, and the spinning box never causes a GPUI frame.

use crate::geometry::{self, BOX_MM};
use crate::native::{self, MetalLayerView};
use crate::perf;
use crate::theme_follow::ViewportLook;
use cad_render::{
    CameraCommand, Command, FrameStats, Gesture, RenderEvent, ViewportConfig, ViewportHandle,
    ViewportSender,
};
use cad_ui::shell;
use cad_ui::theme::{self, TypeStyle as _};
use cad_ui::tokens::{self, Material};
use gpui::{
    App, Bounds, Context, FocusHandle, Focusable, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, NativeView, ParentElement, PinchEvent, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, Styled, Window, canvas, div, prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// What the viewport tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewportEvent {
    /// The geometry worker could not build the model (the owner shows the error toast).
    GeometryFailed {
        /// The kernel's own words, for the log.
        reason: String,
    },
}

impl gpui::EventEmitter<ViewportEvent> for Viewport {}

pub struct Viewport {
    // Field order is the drop order. `render` must go first: its thread owns a wgpu surface that
    // refers to the layer, and joining it is what makes releasing `native` below sound. `Drop`
    // below also does this explicitly.
    render: Option<ViewportHandle>,
    view: Option<NativeView>,
    native: Option<MetalLayerView>,
    /// Why the viewport is unavailable, if it is.
    status: Option<String>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    last_resize: Rc<Cell<(u32, u32, u32)>>,
    drag_from: Option<Point<Pixels>>,
    drag_events: u32,
    /// Gesture events (pinch or scroll) that produced a camera command.
    gesture_events: u32,
    /// Times `render` ran. Gestures must not change it (they never notify).
    /// Only read by tests, but cheap and always kept so the test sees the real render path.
    render_count: Cell<u32>,
    dark: bool,
    reduce_motion: bool,
    /// The background last given to the `NativeView` (SELFTEST compares it with the token).
    applied_background: Option<gpui::Hsla>,
    /// The scale the reporter last applied. A test hook can override it (see
    /// [`Viewport::debug_override_scale`]).
    scale: Rc<Cell<f32>>,
    scale_override: Rc<Cell<Option<f32>>>,
    layer: Option<objc2::rc::Retained<objc2_quartz_core::CAMetalLayer>>,
    /// The host's focus handle: a Tab stop with the `Viewport` key context, so `cmd-0` works
    /// while it has focus (ADR 0008).
    focus: FocusHandle,
    zoom_to_fit_count: u32,
    /// Where the geometry worker reports a failed build (also the test hook for injecting one).
    #[cfg(test)]
    failure_sink: geometry::FailureSink,
}

impl Viewport {
    pub fn new(
        dark: bool,
        auto_rotate: bool,
        reduce_motion: bool,
        process_start_ms: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let scale = window.scale_factor();
        let (failures, mut failure_rx) =
            futures::channel::mpsc::unbounded::<geometry::GeometryFailure>();
        let mut this = Self {
            render: None,
            view: None,
            native: None,
            status: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            last_resize: Rc::new(Cell::new((0, 0, 0))),
            drag_from: None,
            drag_events: 0,
            gesture_events: 0,
            render_count: Cell::new(0),
            dark,
            reduce_motion,
            applied_background: None,
            scale: Rc::new(Cell::new(scale)),
            scale_override: Rc::new(Cell::new(None)),
            layer: None,
            focus: cx.focus_handle(),
            zoom_to_fit_count: 0,
            #[cfg(test)]
            failure_sink: failures.clone(),
        };
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(failure) = failure_rx.next().await {
                let alive = this.update(cx, |_, cx| {
                    cx.emit(ViewportEvent::GeometryFailed {
                        reason: failure.reason,
                    });
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        match Self::start(
            dark,
            auto_rotate,
            reduce_motion,
            process_start_ms,
            window,
            cx,
        ) {
            Ok((render, view, native)) => {
                geometry::spawn_box_worker(render.sender(), failures);
                this.layer = Some(native.layer());
                this.render = Some(render);
                this.view = Some(view);
                this.native = Some(native);
                this.apply_background(cx);
            }
            Err(why) => {
                eprintln!("viewport unavailable: {why}");
                this.status = Some(why);
            }
        }
        this
    }

    /// Test hook: where a worker would report a failed build. Sending here is what an injected
    /// geometry error looks like to the viewport.
    #[cfg(test)]
    pub(crate) fn failure_sink(&self) -> geometry::FailureSink {
        self.failure_sink.clone()
    }

    #[allow(clippy::type_complexity)]
    fn start(
        dark: bool,
        auto_rotate: bool,
        reduce_motion: bool,
        process_start_ms: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(ViewportHandle, NativeView, MetalLayerView), String> {
        let native = MetalLayerView::new(f64::from(window.scale_factor()))
            .ok_or("the viewport must be created on the main thread")?;
        // SAFETY: `native.view_ptr()` is a live NSView that is not in any hierarchy yet; GPUI
        // retains it, and `native` keeps its own reference too.
        let view = unsafe { NativeView::new(native.view_ptr(), window, cx) }
            .map_err(|e| format!("NativeView: {e}"))?;
        let first = Arc::new(perf::FirstPresent::new(process_start_ms));
        let shell = Arc::clone(&first);
        // The first callback runs with the shell's first frame, the second after it was presented.
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |_, _| shell.shell());
        });
        let config = ViewportConfig {
            theme: ViewportLook::new(dark).render,
            auto_rotate,
            reduce_motion,
            on_event: Some(Arc::new(move |event| match event {
                RenderEvent::FirstPresent => first.viewport(),
                RenderEvent::Stats(s) => eprintln!(
                    "fps={:5.1} frame_ms p50={:.2} p95={:.2} max={:.2} frames={}",
                    s.fps, s.p50_ms, s.p95_ms, s.max_ms, s.frames
                ),
                RenderEvent::Error(e) => eprintln!("render error: {e}"),
            })),
        };
        // SAFETY: `native.layer_ptr()` is the live CAMetalLayer of `native`. The returned handle
        // is stored in `Viewport::render`, which is dropped (thread joined, surface destroyed)
        // before `Viewport::native` is released: by field order and by `Viewport::drop`.
        let render = unsafe { ViewportHandle::spawn_on_metal_layer(native.layer_ptr(), config) }
            .map_err(|e| e.to_string())?;
        Ok((render, view, native))
    }

    fn apply_background(&mut self, cx: &mut App) {
        let background = ViewportLook::new(self.dark).background;
        self.applied_background = Some(background);
        if let Some(view) = &self.view {
            view.set_background(background, cx);
        }
    }

    /// Follow a theme switch: the `NativeView` background and the renderer clear color change
    /// together, from the same token.
    pub fn set_dark(&mut self, dark: bool, cx: &mut App) {
        self.dark = dark;
        self.apply_background(cx);
        if let Some(r) = &self.render {
            r.send(Command::Theme(ViewportLook::new(dark).render));
        }
    }

    /// Follow Reduce Motion: while on, the auto-orbit does not run.
    pub fn set_reduce_motion(&mut self, on: bool) {
        if self.reduce_motion == on {
            return; // nothing changed: no command, no redraw
        }
        self.reduce_motion = on;
        if let Some(r) = &self.render {
            r.send(Command::ReduceMotion(on));
        }
    }

    pub fn reduce_motion(&self) -> bool {
        self.reduce_motion
    }

    /// The background last given to the `NativeView`.
    pub fn applied_background(&self) -> Option<gpui::Hsla> {
        self.applied_background
    }

    /// The host's focus handle (F6 and the shell focus it).
    pub fn host_focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// How many times `view.zoom_to_fit` reached the viewport (SELFTEST).
    pub fn zoom_to_fit_count(&self) -> u32 {
        self.zoom_to_fit_count
    }

    /// `view.zoom_to_fit`: reframes the camera. The workspace root handles the action (it is
    /// bound in the `Workspace` context, so it works wherever focus is in the main window) and
    /// calls this.
    pub fn zoom_to_fit(&mut self) {
        self.zoom_to_fit_count = self.zoom_to_fit_count.saturating_add(1);
        self.send_camera(CameraCommand::Reframe);
    }

    pub fn is_dark(&self) -> bool {
        self.dark
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    pub fn drag_events(&self) -> u32 {
        self.drag_events
    }

    /// Gesture events that produced a camera command (SELFTEST and tests).
    pub fn gesture_events(&self) -> u32 {
        self.gesture_events
    }

    /// How many times this view has rendered (tests: gestures must leave it unchanged).
    #[cfg(test)]
    pub fn render_count(&self) -> u32 {
        self.render_count.get()
    }

    /// Turn a trackpad or wheel gesture into a camera command for the render thread. Never
    /// notifies GPUI: the camera lives on the render thread, which redraws itself.
    fn gesture(&mut self, g: Gesture) {
        let h = f32::from(self.bounds.get().size.height);
        if let Some(command) = cad_render::camera_command(g, h) {
            // Drags have their own counter (`drag_events`).
            if !matches!(g, Gesture::Drag { .. }) {
                self.gesture_events = self.gesture_events.saturating_add(1);
            }
            self.send_camera(command);
        }
    }

    pub fn handle(&self) -> Option<&ViewportHandle> {
        self.render.as_ref()
    }

    pub fn device_scale(&self) -> f32 {
        self.scale.get()
    }

    /// **Test-only** hook for `SELFTEST`: pretend the backing scale is `scale` (`None` restores
    /// the window's). It takes effect on the next paint, through the same path a real change
    /// takes. It is a no-op unless the process runs with `SELFTEST=1`, so it cannot affect a
    /// normal session.
    #[doc(hidden)]
    pub fn debug_override_scale(&self, scale: Option<f32>, cx: &mut Context<Self>) {
        if std::env::var("SELFTEST").as_deref() != Ok("1") {
            return;
        }
        self.scale_override.set(scale);
        cx.notify();
    }

    /// The layer's `bounds × contentsScale`, what the compositor expects (main thread).
    pub fn layer_pixel_size(&self) -> Option<(u32, u32)> {
        self.layer.as_deref().map(native::layer_pixel_size)
    }

    /// The layer's `drawableSize` (main thread).
    pub fn layer_drawable_size(&self) -> Option<(u32, u32)> {
        self.layer.as_deref().map(native::layer_drawable_size)
    }

    /// The layer's `contentsScale` (main thread).
    pub fn layer_contents_scale(&self) -> Option<f64> {
        self.layer.as_deref().map(|l| l.contentsScale())
    }

    pub fn set_auto_rotate(&self, on: bool) {
        if let Some(r) = &self.render {
            r.send(Command::Camera(CameraCommand::AutoRotate(on)));
        }
    }

    /// Stop the render thread and return the whole-run frame statistics.
    pub fn finish(&mut self) -> FrameStats {
        self.render
            .take()
            .map_or_else(FrameStats::default, ViewportHandle::shutdown)
    }

    fn send_camera(&self, command: CameraCommand) {
        if let Some(r) = &self.render {
            r.send(Command::Camera(command));
        }
    }

    /// Report the element's device-pixel size to the render thread when it changes.
    fn resize_reporter(
        sender: Option<ViewportSender>,
        bounds_cell: Rc<Cell<Bounds<Pixels>>>,
        last: Rc<Cell<(u32, u32, u32)>>,
        layer: Option<objc2::rc::Retained<objc2_quartz_core::CAMetalLayer>>,
        scale_cell: Rc<Cell<f32>>,
        scale_override: Rc<Cell<Option<f32>>>,
    ) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        move |bounds, window, _cx| {
            bounds_cell.set(bounds);
            let scale = scale_override
                .get()
                .unwrap_or_else(|| window.scale_factor());
            scale_cell.set(scale);
            // N3: keep `contentsScale` in step with the backing scale, here on the main thread.
            if let Some(l) = &layer {
                native::sync_contents_scale(l, f64::from(scale));
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (w, h) = (
                (f32::from(bounds.size.width) * scale).round().max(0.0) as u32,
                (f32::from(bounds.size.height) * scale).round().max(0.0) as u32,
            );
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let key = (w, h, (scale * 100.0) as u32);
            if last.get() != key {
                last.set(key);
                if let Some(s) = &sender {
                    s.send(Command::Resize {
                        width_px: w,
                        height_px: h,
                        scale,
                    });
                }
            }
        }
    }
}

impl Drop for Viewport {
    fn drop(&mut self) {
        // Order matters (ADR 0002 step 2): stop and join the render thread first, so the surface
        // is gone before the NSView and CAMetalLayer it refers to are released.
        drop(self.render.take());
        drop(self.view.take());
        drop(self.native.take());
    }
}

impl Focusable for Viewport {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Viewport {
    #[allow(clippy::too_many_lines)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_count
            .set(self.render_count.get().wrapping_add(1));
        let tokens = theme::colors(self.dark, Material::Translucent); // only chip/text tokens, same in both materials
        let reporter = Self::resize_reporter(
            self.render.as_ref().map(ViewportHandle::sender),
            self.bounds.clone(),
            self.last_resize.clone(),
            self.layer.clone(),
            self.scale.clone(),
            self.scale_override.clone(),
        );
        let (dx, dy, dz) = BOX_MM;
        let ring = shell::ring_visible(&self.focus, "region-viewport", window, cx);
        let mut root = div()
            .id("viewport-host")
            .role(gpui::Role::Region)
            .aria_label(shell::Region::Viewport.label())
            .key_context("Viewport")
            .track_focus(&shell::viewport_focus(&self.focus))
            .relative()
            .size_full();
        if let Some(view) = &self.view {
            root = root.child(view.clone());
        }
        // The reason was logged when it was set; the screen says what to do.
        if self.status.is_some() {
            root = root.child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(tokens.text_secondary)
                    .child("The 3D view couldn't start. Quit cadApp and open it again."),
            );
        }
        root
            // Transparent input layer over the native view. `occlude` keeps the mouse in GPUI,
            // so an orbit drag is handled here and never leaks into the side panel.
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
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus, cx);
                            this.drag_from = Some(e.position);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, _| {
                            this.drag_from = None;
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| {
                        if e.pressed_button != Some(MouseButton::Left) {
                            this.drag_from = None;
                            return;
                        }
                        let Some(from) = this.drag_from else { return };
                        let d = e.position - from;
                        this.gesture(Gesture::Drag {
                            dx: f32::from(d.x),
                            dy: f32::from(d.y),
                            shift: e.modifiers.shift,
                        });
                        this.drag_from = Some(e.position);
                        this.drag_events = this.drag_events.saturating_add(1);
                    }))
                    // Trackpad: two-finger scroll orbits, shift-scroll pans, pinch zooms. Mouse
                    // wheel (non-precise lines) zooms. Momentum events are accepted (macOS gives
                    // them no distinct phase here, so the coast after a swipe orbits on).
                    .on_scroll(cx.listener(|this, e: &ScrollEvent, _, _| {
                        let (dx, dy, precise) = match e.delta {
                            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y), true),
                            ScrollDelta::Lines(l) => (l.x, l.y, false),
                        };
                        this.gesture(Gesture::Scroll {
                            dx,
                            dy,
                            precise,
                            shift: e.modifiers.shift,
                        });
                    }))
                    .on_pinch(cx.listener(|this, e: &PinchEvent, _, _| {
                        this.gesture(Gesture::Pinch { delta: e.delta });
                    }))
                    .child(canvas(reporter, |_, (), _, _| {}).size_full()),
            )
            .child(
                // A GPUI overlay drawn above the native viewport (composition check).
                div()
                    .absolute()
                    .top(px(tokens::SPACE_3))
                    .left(px(tokens::SPACE_3))
                    .px(px(tokens::SPACE_2))
                    .py(px(tokens::SPACE_1))
                    .rounded(px(tokens::RADIUS_CARD))
                    .shadow(theme::shadows(&tokens, tokens::ELEVATION_1))
                    .type_step(tokens::TYPE_CAPTION)
                    .bg(tokens.surface_overlay)
                    .text_color(tokens.text_secondary)
                    .child(format!("Perspective  ·  {dx:.0} × {dy:.0} × {dz:.0} mm")),
            )
            .when(ring, |d| d.child(shell::focus_ring(&tokens)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Viewport, ViewportEvent};
    use crate::theme_follow::ViewportLook;
    use gpui::{
        Modifiers, PinchEvent, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, point, px,
    };

    /// A theme switch updates the `NativeView` background to the token (no render thread needed).
    #[gpui::test]
    fn set_dark_updates_the_background_from_the_viewport_token(cx: &mut TestAppContext) {
        let (vp, cx) =
            cx.add_window_view(|window, cx| Viewport::new(false, false, false, 0.0, window, cx));
        vp.update(cx, |v, cx| {
            for dark in [true, false, true] {
                v.set_dark(dark, cx);
                assert_eq!(v.is_dark(), dark);
                assert_eq!(
                    v.applied_background(),
                    Some(ViewportLook::new(dark).background)
                );
            }
        });
    }

    /// A failure reported by the geometry worker reaches the owner as exactly one event.
    #[gpui::test]
    fn a_worker_failure_becomes_one_viewport_event(cx: &mut TestAppContext) {
        let (vp, cx) =
            cx.add_window_view(|window, cx| Viewport::new(false, false, false, 0.0, window, cx));
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = std::rc::Rc::clone(&seen);
        let _sub = cx.update(|_, cx| {
            cx.subscribe(&vp, move |_, event: &ViewportEvent, _| {
                log.borrow_mut().push(event.clone());
            })
        });
        let sink = vp.read_with(cx, |v, _| v.failure_sink());
        sink.unbounded_send(crate::geometry::GeometryFailure {
            reason: "injected".to_owned(),
        })
        .expect("the viewport is listening");
        cx.run_until_parked();
        assert_eq!(
            *seen.borrow(),
            [ViewportEvent::GeometryFailed {
                reason: "injected".to_owned()
            }]
        );
    }

    #[gpui::test]
    fn set_reduce_motion_is_recorded(cx: &mut TestAppContext) {
        let (vp, cx) =
            cx.add_window_view(|window, cx| Viewport::new(false, true, false, 0.0, window, cx));
        vp.update(cx, |v, _| {
            assert!(!v.reduce_motion());
            v.set_reduce_motion(true);
            assert!(v.reduce_motion());
            v.set_reduce_motion(false);
            assert!(!v.reduce_motion());
        });
    }

    /// Pinch, two-finger scroll, shift-scroll and wheel reach the input layer, produce camera
    /// commands, ignore NaN, and never re-render (so never notify) the view.
    #[gpui::test]
    fn gestures_reach_the_camera_without_rendering(cx: &mut TestAppContext) {
        let (vp, cx) =
            cx.add_window_view(|window, cx| Viewport::new(false, false, false, 0.0, window, cx));
        cx.run_until_parked();
        let at = point(px(200.0), px(200.0));
        let scroll = |dx: f32, dy: f32, precise: bool, shift: bool| ScrollEvent {
            position: at,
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
        };
        let pinch = |delta: f32| PinchEvent {
            position: at,
            delta,
            ..PinchEvent::default()
        };
        let (renders, events) = vp.read_with(cx, |v, _| (v.render_count(), v.gesture_events()));
        cx.simulate_event(pinch(0.1));
        cx.simulate_event(scroll(8.0, 4.0, true, false));
        cx.simulate_event(scroll(8.0, 4.0, true, true));
        cx.simulate_event(scroll(0.0, 2.0, false, false));
        // Ignored: non-finite deltas.
        cx.simulate_event(pinch(f32::NAN));
        cx.simulate_event(scroll(f32::NAN, 1.0, true, false));
        cx.simulate_event(scroll(1.0, f32::INFINITY, false, false));
        cx.run_until_parked();
        vp.read_with(cx, |v, _| {
            assert_eq!(
                v.gesture_events(),
                events + 4,
                "four valid gestures counted"
            );
            assert_eq!(
                v.render_count(),
                renders,
                "gestures must not re-render the view"
            );
        });
    }
}
