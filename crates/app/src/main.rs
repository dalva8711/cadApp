//! cadApp desktop application entry point.
//!
//! Phase 0 placeholder: the real window and UI shell arrive in Phases 1–2.

// The GPUI stack is wired in task 1.21 (ADR 0002); the window that uses it arrives in task 1.24.
use gpui as _;
use gpui_base as _;
use gpui_component as _;
use gpui_kit_assets as _;
use gpui_platform as _;

fn main() {
    println!(
        "cadApp {} — crates: {}, {}, {}",
        env!("CARGO_PKG_VERSION"),
        cad_doc::NAME,
        cad_render::NAME,
        cad_ai::NAME,
    );
}
