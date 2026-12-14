//! Document model: feature history, parameters, undo/redo, and file I/O.
//!
//! Placeholder crate created in Phase 0. See `docs/decisions/0001-workspace-layout.md`.

/// Name of this crate, used for startup diagnostics.
pub const NAME: &str = env!("CARGO_PKG_NAME");

/// Workspace crates this crate builds on (see ADR 0001 for the allowed layering).
pub const DEPENDS_ON: &[&str] = &[cad_kernel::NAME, cad_sketch::NAME];

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(super::NAME.starts_with("cad-"));
    }
}
