//! Geometry kernel wrapper: solids, tessellation, and mass properties. Internal unit: millimeters.
//!
//! Placeholder crate created in Phase 0. See `docs/decisions/0001-workspace-layout.md`.

/// Name of this crate, used for startup diagnostics.
pub const NAME: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(super::NAME.starts_with("cad-"));
    }
}
