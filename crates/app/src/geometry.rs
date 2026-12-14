//! The hello-cube geometry, built off the UI and render threads (ADR 0002, "Geometry work").
//!
//! `cad_kernel::Solid` is not `Send`, so the worker builds and tessellates it on its own thread
//! and only the plain-data mesh crosses to the render thread.

use cad_render::{Command, SceneMeshes, ViewportSender};
use std::sync::Arc;

/// Box extents of the hello cube, in millimeters.
pub const BOX_MM: (f64, f64, f64) = (40.0, 30.0, 20.0);
/// Chordal tolerance used to tessellate it, in millimeters.
const TOLERANCE_MM: f64 = 0.1;

/// Build the box on a worker thread and post it to the render thread as `SetScene`.
pub fn spawn_box_worker(sender: ViewportSender) {
    let spawned = std::thread::Builder::new()
        .name("cad-geometry".into())
        .spawn(move || match build_box() {
            Ok(scene) => sender.send(Command::SetScene(Arc::new(scene))),
            Err(e) => eprintln!("geometry: {e}"),
        });
    if let Err(e) = spawned {
        eprintln!("geometry: could not start the worker thread: {e}");
    }
}

fn build_box() -> Result<SceneMeshes, cad_kernel::KernelError> {
    let (dx, dy, dz) = BOX_MM;
    let solid = cad_kernel::make_box(dx, dy, dz)?;
    let mesh = cad_kernel::tessellate(&solid, TOLERANCE_MM)?;
    Ok(SceneMeshes::single(mesh))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_builds_to_twelve_triangles() {
        let scene = build_box().expect("box builds");
        assert_eq!(scene.triangle_count(), 12);
        assert!(scene.validate().is_ok());
    }
}
