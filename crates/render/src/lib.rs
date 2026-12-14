//! wgpu-based 3D viewport: renderer, camera, and picking.
//!
//! Placeholder crate created in Phase 0. See `docs/decisions/0001-workspace-layout.md`.

// Wired in task 1.21 (ADR 0002); the renderer that uses it arrives in task 1.23.
use wgpu as _;

/// Name of this crate, used for startup diagnostics.
pub const NAME: &str = env!("CARGO_PKG_NAME");

/// Workspace crates this crate builds on (see ADR 0001 for the allowed layering).
pub const DEPENDS_ON: &[&str] = &[cad_kernel::NAME];

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(super::NAME.starts_with("cad-"));
    }
}
