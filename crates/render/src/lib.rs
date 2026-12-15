//! wgpu-based 3D viewport: renderer, camera, and picking.
//!
//! Layering (ADR 0001, 0002): this crate depends on `cad-kernel` for [`Mesh`] and on `wgpu`, and
//! on **no UI framework**. The shell hands it a `CAMetalLayer` pointer and plain messages.
//!
//! - [`Camera`]: Z-up orbit camera with the matrix and picking-ray math.
//! - [`MeshRenderer`]: the lit, depth-tested, MSAA mesh pipeline.
//! - [`OffscreenRenderer`]: the same pipeline into a texture and back to the CPU, for tests.
//! - [`ViewportHandle`]: a windowed viewport on its own render thread.
//!
//! Units are millimeters; the world is right-handed with Z up.

mod camera;
mod error;
mod gesture;
mod gpu;
mod math;
mod mesh_renderer;
mod offscreen;
mod scene;
mod stats;
mod theme;
mod viewport;

pub use cad_kernel::Mesh;
pub use camera::{Camera, Ray, ray_triangle};
pub use error::RenderError;
pub use gesture::{Gesture, camera_command};
pub use mesh_renderer::{Frame, MeshRenderer, SAMPLES};
pub use offscreen::{Image, OffscreenRenderer};
pub use scene::{PickHit, SceneMeshes};
pub use stats::FrameStats;
pub use theme::Theme;
pub use viewport::{
    CameraCommand, Command, EventSink, RenderEvent, ViewportConfig, ViewportHandle, ViewportSender,
    collecting_sink,
};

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
