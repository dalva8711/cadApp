//! Geometry kernel wrapper: solids, tessellation, and mass properties.
//!
//! This crate is the only place in cadApp that talks to the geometry kernel (OCCT 8.0.2 through
//! `cadrum`, ADR 0003). Its public API uses **only cadApp-owned types**: an opaque [`Solid`], a
//! plain-data [`Mesh`], and a typed [`KernelError`]. No `cadrum`, `cxx`, `glam` or OCCT type
//! appears in any public signature, so the kernel stays replaceable and the crates above it
//! (`cad-doc`, `cad-render`) stay free of FFI concerns (ADR 0001).
//!
//! # Conventions
//! - **Units:** lengths are millimeters, volumes cubic millimeters.
//! - **Angles:** radians, in parameters named `*_rad`. The file format stores degrees (ADR 0005);
//!   `cad-doc` converts at its boundary, never this crate.
//! - **Coordinates:** right-handed. Meshes wind counter-clockwise seen from outside.
//!
//! # Crash safety (ADR 0003, condition 2)
//! Several kernel entry points cannot report failure across FFI and abort the process on bad
//! input (for example, a zero-size box). Every public function here therefore **validates all of
//! its inputs before calling the kernel** and returns [`KernelError::InvalidInput`] otherwise,
//! and **post-checks** results the kernel can silently get wrong (zero volume, no faces). No
//! input, however malformed, may panic or abort. The limits are public constants
//! ([`MIN_LENGTH_MM`], [`MAX_LENGTH_MM`], [`MIN_CHORDAL_TOL_MM`], [`MAX_CHORDAL_TOL_MM`]).
//!
//! cadrum's `scale`, `mirror`, `rotate` and `align_*` helpers panic on kernel failure; this crate
//! does not call them until they return `Result` (ADR 0003, condition 4 fork).

mod error;
mod limits;
mod mesh;
mod solid;

pub use error::KernelError;
pub use limits::{
    ANGULAR_DEFLECTION_RAD, MAX_CHORDAL_TOL_MM, MAX_LENGTH_MM, MIN_CHORDAL_TOL_MM, MIN_LENGTH_MM,
};
pub use mesh::{Mesh, tessellate};
pub use solid::{Solid, make_box};

/// Name of this crate, used for startup diagnostics.
pub const NAME: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(super::NAME.starts_with("cad-"));
    }
}
