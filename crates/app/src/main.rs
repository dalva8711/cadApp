//! cadApp desktop application entry point: the Phase 1 "hello cube".
//!
//! A GPUI window with a toolbar stub and a side panel, whose viewport shows a box built by
//! `cad-kernel` and drawn by `cad-render` on its own render thread.
//!
//! Environment contract (shared with the UI spikes):
//! - `THEME=light|dark`: overrides the saved theme for this run; choosing a theme still saves
//! - `RUN_SECS=N`: quit after N seconds and print a frame-rate summary
//! - `REDUCE_MOTION=1`: behave as if macOS Reduce Motion were on (the auto-orbit stops, animations are instant)
//! - `REDUCE_TRANSPARENCY=1`: behave as if macOS Reduce Transparency were on (opaque window and surfaces)
//! - `PAUSE=1`: start with the camera still (idle measurements)
//! - `SIDEBAR_FIXTURE=typical|error`: show a UI fixture tree in the sidebar (Phase 2 has no document; default empty)
//! - `SELFTEST=1`: drive the app with synthetic `NSEvent`s and exit 0 on `SELFTEST PASS`
//! - `CADAPP_CONFIG_DIR=/abs/path`: keep `settings.json` there instead of Application Support
//!   (under `SELFTEST=1` without it, a per-process temporary folder is used)
//!
//! It prints `FIRST_PRESENT_MS=<ms since process start>` once and frame-rate lines every 2 s.

mod app_state;
mod commands;
mod geometry;
mod identity;
mod inspector;
mod native;
mod perf;
mod selection;
mod selftest;
mod settings;
mod sidebar;
mod theme_follow;
mod toolbar;
mod viewport;
mod workspace;

use cad_ui::Root;
use cad_ui::tokens;
use cad_ui::widgets;
use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, point, px, size,
};
use std::rc::Rc;
use workspace::Workspace;

fn main() {
    eprintln!(
        "cadApp {} (crates: {}, {}, {}, {}, {})",
        env!("CARGO_PKG_VERSION"),
        cad_doc::NAME,
        cad_kernel::NAME,
        cad_render::NAME,
        cad_ai::NAME,
        cad_ui::NAME,
    );
    let app = gpui_platform::application().with_assets(widgets::AppAssets);
    app.run(|cx: &mut App| {
        widgets::init(cx);
        // A numeric field hides the pointer while its label is scrubbed (cad-ui makes no AppKit
        // calls, so the host supplies this).
        cad_ui::number_field::install_pointer_visibility(cx, native::set_pointer_hidden);
        settings::app::init(cx);
        commands::install(cx, &workspace::app_command_sink());
        commands::install_native_items(
            cx,
            &commands::native_items::WindowOps {
                close: Rc::new(|| native::perform_on_key_window(native::KeyWindowAction::Close)),
                minimize: Rc::new(|| {
                    native::perform_on_key_window(native::KeyWindowAction::Minimize);
                }),
                zoom: Rc::new(|| native::perform_on_key_window(native::KeyWindowAction::Zoom)),
            },
        );
        // Quit when no document window remains (Phase 2 has one: the main window), rather than
        // leave a running app with no document and no way to open one. Closing Settings or About
        // doesn't count. Phase 7 (documents) revisits this.
        cx.on_window_closed(|cx, id| {
            if workspace::is_document_window(cx, id) {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(app_state::AppState::UNTITLED.into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(
                        px(tokens::TRAFFIC_LIGHTS_X),
                        px(tokens::TRAFFIC_LIGHTS_Y),
                    )),
                }),
                window_min_size: Some(size(px(tokens::WINDOW_MIN.0), px(tokens::WINDOW_MIN.1))),
                window_background: WindowBackgroundAppearance::Blurred,
                ..Default::default()
            },
            |window, cx| {
                let workspace = cx.new(|cx| Workspace::new(window, cx));
                cx.new(|cx| Root::new(workspace, window, cx))
            },
        )
        .detach();
        cx.activate(true);
    });
}
