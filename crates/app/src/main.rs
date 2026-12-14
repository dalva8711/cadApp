//! cadApp desktop application entry point.
//!
//! Phase 0 placeholder: the real window and UI shell arrive in Phases 1–2.

fn main() {
    println!(
        "cadApp {} — crates: {}, {}, {}",
        env!("CARGO_PKG_VERSION"),
        cad_doc::NAME,
        cad_render::NAME,
        cad_ai::NAME,
    );
}
