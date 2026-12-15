//! The `NSView` + `CAMetalLayer` pair that hosts the wgpu viewport (ADR 0002, "Viewport
//! integration", step 1). All `AppKit` code of the viewport path lives here.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_quartz_core::CAMetalLayer;
use std::ffi::c_void;
use std::ptr::NonNull;

/// A layer-hosting view whose layer is a `CAMetalLayer`.
///
/// Dropping this releases the view and layer. Anything that renders into the layer (the
/// `cad_render::ViewportHandle`) must be dropped first; see `Viewport`'s `Drop`.
pub struct MetalLayerView {
    view: Retained<NSView>,
    layer: Retained<CAMetalLayer>,
}

impl MetalLayerView {
    /// Create the view and layer. Must run on the main thread, which GPUI's UI code does.
    pub fn new(scale: f64) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let layer = CAMetalLayer::new();
        layer.setContentsScale(scale);
        layer.setOpaque(true);
        let view = NSView::new(mtm);
        // Layer-hosting: the layer is set *before* `wantsLayer`, so AppKit keeps the
        // CAMetalLayer's frame in sync with the view's frame, which GPUI owns.
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        Some(Self { view, layer })
    }

    /// A retained handle to the layer, for the main-thread resize reporter (N3).
    pub fn layer(&self) -> Retained<CAMetalLayer> {
        self.layer.clone()
    }

    /// The view, as the opaque pointer `gpui::NativeView::new` takes.
    pub fn view_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.view).cast()
    }

    /// The layer, as the opaque pointer `cad_render` takes.
    pub fn layer_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.layer).cast()
    }
}

/// Set `contentsScale` when it differs from `scale` (N3: moving between Retina and non-Retina
/// displays). Main thread only, which is where GPUI's paint callbacks run.
pub fn sync_contents_scale(layer: &CAMetalLayer, scale: f64) {
    if (layer.contentsScale() - scale).abs() > 1e-6 {
        layer.setContentsScale(scale);
    }
}

/// The layer's bounds times its `contentsScale`, in device pixels: what the compositor expects
/// the drawable to be. Main thread only.
pub fn layer_pixel_size(layer: &CAMetalLayer) -> (u32, u32) {
    let b = layer.bounds();
    let s = layer.contentsScale();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (
        (b.size.width * s).round().max(0.0) as u32,
        (b.size.height * s).round().max(0.0) as u32,
    )
}

/// The layer's current `drawableSize` (set by wgpu on `configure`), in device pixels.
pub fn layer_drawable_size(layer: &CAMetalLayer) -> (u32, u32) {
    let d = layer.drawableSize();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (
        d.width.round().max(0.0) as u32,
        d.height.round().max(0.0) as u32,
    )
}
