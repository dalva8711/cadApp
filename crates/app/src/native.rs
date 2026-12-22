//! The `NSView` + `CAMetalLayer` pair that hosts the wgpu viewport (ADR 0002, "Viewport
//! integration", step 1). All `AppKit` code of the viewport path lives here.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::NSView;
use objc2_quartz_core::CAMetalLayer;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};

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

static POINTER_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Whether [`set_pointer_hidden`] has hidden the pointer (SELFTEST reads it).
pub fn pointer_hidden() -> bool {
    POINTER_HIDDEN.load(Ordering::Relaxed)
}

/// Hides or shows the mouse pointer for a numeric field's scrub drag (design-system.md section
/// 10.7). `NSCursor` hide and unhide are counted, so this keeps its own flag and never nests: a
/// repeated hide or unhide is ignored. Main thread only.
pub fn set_pointer_hidden(hidden: bool) {
    use objc2_app_kit::NSCursor;
    if MainThreadMarker::new().is_none() || POINTER_HIDDEN.swap(hidden, Ordering::Relaxed) == hidden
    {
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
    use objc2_app_kit::NSApplication;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    NSApplication::sharedApplication(mtm).setAppearance(appearance(dark).as_deref());
}

fn appearance(dark: Option<bool>) -> Option<Retained<objc2_app_kit::NSAppearance>> {
    use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
    // SAFETY: the name statics are AppKit's constant NSStrings, valid for the process lifetime.
    dark.and_then(|d| unsafe {
        NSAppearance::appearanceNamed(if d {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        })
    })
}

/// Whether `AppKit` considers `window` zoomed (Window > Zoom, or a double-click on the title). GPUI's
/// `is_maximized` compares with the display's whole visible area, which a zoomed window doesn't
/// always fill. `false` where there is no native window (tests).
pub fn is_zoomed(window: &gpui::Window) -> bool {
    use raw_window_handle::RawWindowHandle;
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return false;
    };
    // SAFETY: GPUI's handle holds its live content NSView, which `window` keeps alive for this
    // call, and this is the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.window().is_some_and(|w| w.isZoomed())
}

/// Sets the appearance of our visible windows titled `title`, which is what `AppKit` draws a
/// native title bar in: `Some(true)` is dark, `Some(false)` light, `None` follows the app and the
/// Mac. `AppKit` calls back into GPUI, so run it from a spawned foreground task (ADR 0008). Does
/// nothing off the main thread.
pub fn set_window_appearance(title: &str, dark: Option<bool>) {
    use objc2_app_kit::NSAppearanceCustomization as _;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let appearance = appearance(dark);
    for window in &objc2_app_kit::NSApplication::sharedApplication(mtm).windows() {
        if window.isVisible() && window.title().to_string() == title {
            window.setAppearance(appearance.as_deref());
        }
    }
}

/// Whether the visible window titled `title` draws its native parts dark (SELFTEST).
pub fn window_is_dark(title: &str) -> Option<bool> {
    use objc2_app_kit::NSAppearanceCustomization as _;
    let mtm = MainThreadMarker::new()?;
    objc2_app_kit::NSApplication::sharedApplication(mtm)
        .windows()
        .iter()
        .find(|w| w.isVisible() && w.title().to_string() == title)
        .map(|w| w.effectiveAppearance().name().to_string().contains("Dark"))
}

/// Shows the standard About panel with the app's name and version (`app.about`, task 2.31).
/// Outside a bundle `AppKit` would show the process name (`cad-app`), so both are passed in.
/// Main thread only; does nothing elsewhere.
pub fn show_about_panel(name: &str, version: &str) {
    use objc2_app_kit::{
        NSAboutPanelOptionApplicationName, NSAboutPanelOptionApplicationVersion, NSApplication,
    };
    use objc2_foundation::{NSDictionary, NSString};
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let name = NSString::from_str(name);
    let version = NSString::from_str(version);
    // SAFETY: the keys are AppKit's constant NSStrings, valid for the process lifetime.
    let keys = unsafe {
        [
            NSAboutPanelOptionApplicationName,
            NSAboutPanelOptionApplicationVersion,
        ]
    };
    let values: [&AnyObject; 2] = [name.as_ref(), version.as_ref()];
    let options = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: main thread (checked above); both values are NSStrings, the type AppKit documents
    // for these two keys.
    unsafe { app.orderFrontStandardAboutPanelWithOptions(&options) };
}

/// Which standard window action to send to the key window.
#[derive(Clone, Copy, Debug)]
pub enum KeyWindowAction {
    /// `performClose:` (the close button's path, so a window can still refuse).
    Close,
    /// `performMiniaturize:`.
    Minimize,
    /// `performZoom:`.
    Zoom,
}

/// Sends a standard window action to the key window, GPUI's or not (the About panel too). Does
/// nothing when no window is key. Main thread only; does nothing elsewhere.
pub fn perform_on_key_window(action: KeyWindowAction) {
    use objc2_app_kit::NSApplication;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window) = NSApplication::sharedApplication(mtm).keyWindow() else {
        return;
    };
    match action {
        KeyWindowAction::Close => window.performClose(None),
        KeyWindowAction::Minimize => window.performMiniaturize(None),
        KeyWindowAction::Zoom => window.performZoom(None),
    }
}

/// Makes the top-level menu titled `title` the app's Help menu (`NSApp.helpMenu`), so macOS adds
/// its search field. GPUI's `set_menus` doesn't, and it replaces the bar, so call this after each
/// rebuild. Main thread only; does nothing elsewhere or when there is no such menu.
pub fn register_help_menu(title: &str) {
    use objc2_app_kit::NSApplication;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(bar) = app.mainMenu() else {
        return;
    };
    let help = (0..bar.numberOfItems())
        .filter_map(|i| bar.itemAtIndex(i))
        .find(|item| item.title().to_string() == title)
        .and_then(|item| item.submenu());
    if let Some(help) = help {
        app.setHelpMenu(Some(&help));
    }
}
