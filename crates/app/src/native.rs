//! The `NSView` + `CAMetalLayer` pair that hosts the wgpu viewport (ADR 0002, "Viewport
//! integration", step 1). All `AppKit` code of the viewport path lives here.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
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

/// `NSWorkspace.accessibilityDisplayShouldReduceTransparency` (System Settings, Accessibility,
/// Display, "Reduce transparency"). Main thread only.
pub fn reduce_transparency_enabled() -> bool {
    use objc2_app_kit::NSWorkspace;
    if MainThreadMarker::new().is_none() {
        return false;
    }
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

/// `NSWorkspace.accessibilityDisplayShouldReduceMotion` (System Settings, Accessibility, Display,
/// "Reduce motion"). Main thread only.
pub fn reduce_motion_enabled() -> bool {
    use objc2_app_kit::NSWorkspace;
    if MainThreadMarker::new().is_none() {
        return false;
    }
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Hides or shows the mouse pointer for a numeric field's scrub drag (design-system.md section
/// 10.7). `NSCursor` hide and unhide are counted, so this keeps its own flag and never nests: a
/// repeated hide or unhide is ignored. Main thread only.
pub fn set_pointer_hidden(hidden: bool) {
    use objc2_app_kit::NSCursor;
    use std::sync::atomic::{AtomicBool, Ordering};
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    if MainThreadMarker::new().is_none() || HIDDEN.swap(hidden, Ordering::Relaxed) == hidden {
        return;
    }
    if hidden {
        NSCursor::hide();
    } else {
        NSCursor::unhide();
    }
}

/// Observes `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` (Reduce Transparency and
/// Reduce Motion both post it) and sends `()` on each
/// change. Dropping it removes the observer.
pub struct DisplayOptionsObserver {
    token: Retained<AnyObject>,
}

impl DisplayOptionsObserver {
    /// Main thread only; `None` elsewhere. The block only does a channel send, so it is safe on
    /// whichever thread `AppKit` posts from.
    pub fn new(tx: futures::channel::mpsc::UnboundedSender<()>) -> Option<Self> {
        use objc2_app_kit::{
            NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
        };
        MainThreadMarker::new()?;
        let block = block2::RcBlock::new(move |_note: NonNull<AnyObject>| {
            // A closed receiver just means the window is gone.
            let _ = tx.unbounded_send(());
        });
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: main thread (checked above). The name is AppKit's static NSString; a nil object
        // and a nil queue are allowed; the block is copied by the center. It runs on whichever thread posts (queue nil); that is
        // sound because its only captured value, the `UnboundedSender`, is `Send + Sync`
        // (`RcBlock` itself does not require `Send`).
        let token: Option<Retained<AnyObject>> = unsafe {
            msg_send![&*center,
                addObserverForName: NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                object: std::ptr::null_mut::<AnyObject>(),
                queue: std::ptr::null_mut::<AnyObject>(),
                usingBlock: &*block]
        };
        Some(Self { token: token? })
    }
}

impl Drop for DisplayOptionsObserver {
    fn drop(&mut self) {
        if MainThreadMarker::new().is_none() {
            return;
        }
        let center = objc2_app_kit::NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: main thread; `token` came from `addObserverForName:...` on this same center.
        unsafe {
            let _: () = msg_send![&*center, removeObserver: &*self.token];
        }
    }
}

/// Post the Reduce Transparency notification as the OS would (SELFTEST of the observer path).
/// SELFTEST only: never call from UI or AI tool paths.
pub fn post_display_options_changed() {
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    if MainThreadMarker::new().is_none() {
        return;
    }
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: main thread (checked above); the name is AppKit's static NSString, object is nil.
    unsafe {
        let _: () = msg_send![&*center,
            postNotificationName: NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
            object: std::ptr::null_mut::<AnyObject>()];
    }
}

/// Override `NSApp.appearance`: `Some(true)` is Dark Aqua, `Some(false)` Aqua, `None` follows the
/// system again. Every window inherits it, so this drives the same path as flipping the system
/// appearance. SELFTEST only: never call from UI or AI tool paths.
pub fn set_app_appearance(dark: Option<bool>) {
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: the name statics are AppKit's constant NSStrings, valid for the process lifetime.
    let appearance = dark.and_then(|d| unsafe {
        NSAppearance::appearanceNamed(if d {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        })
    });
    NSApplication::sharedApplication(mtm).setAppearance(appearance.as_deref());
}
