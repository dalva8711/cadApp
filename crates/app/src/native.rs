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

    /// The view, as the opaque pointer `gpui::NativeView::new` takes.
    pub fn view_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.view).cast()
    }

    /// The layer, as the opaque pointer `cad_render` takes.
    pub fn layer_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.layer).cast()
    }
}
