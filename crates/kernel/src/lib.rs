//! Geometry kernel wrapper: solids, tessellation, and mass properties. Internal unit: millimeters.
//!
//! Placeholder crate created in Phase 0. See `docs/decisions/0001-workspace-layout.md`.

// Wired in task 1.21 (ADR 0003); the API that uses them arrives in task 1.22.
use cadrum as _;
use thiserror as _;

/// Name of this crate, used for startup diagnostics.
pub const NAME: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(super::NAME.starts_with("cad-"));
    }
}
