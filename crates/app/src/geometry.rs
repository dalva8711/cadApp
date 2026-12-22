//! The hello-cube geometry, built off the UI and render threads (ADR 0002, "Geometry work").
//!
//! `cad_kernel::Solid` is not `Send`, so the worker builds and tessellates it on its own thread
//! and only the plain-data mesh crosses to the render thread.

use cad_render::{Command, SceneMeshes, ViewportSender};
use futures::channel::mpsc::UnboundedSender;
use std::sync::Arc;

/// Box extents of the hello cube, in millimeters.
pub const BOX_MM: (f64, f64, f64) = (40.0, 30.0, 20.0);
/// Chordal tolerance used to tessellate it, in millimeters.
const TOLERANCE_MM: f64 = 0.1;

/// A model build that failed on the worker (the geometry worker's only way to report one; the
/// UI turns it into the "model build failed" toast, `AppState::report_geometry_failure`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeometryFailure {
    /// What went wrong, as the kernel's own words (logged; the toast stays plain).
    pub reason: String,
}

/// Where a worker reports failures. Unbounded, so the worker never blocks on the UI.
pub type FailureSink = UnboundedSender<GeometryFailure>;

/// Build the box on a worker thread and post it to the render thread as `SetScene`. A failure
/// (an error or even a panic inside the kernel) goes to `failures` instead, exactly once.
pub fn spawn_box_worker(sender: ViewportSender, failures: FailureSink) {
    let on_failure = failures.clone();
    let spawned = std::thread::Builder::new()
        .name("cad-geometry".into())
        .spawn(move || {
            run_build(
                build_box,
                |scene| {
                    sender.send(Command::SetScene(Arc::new(scene)));
                },
                &failures,
            );
        });
    if let Err(e) = spawned {
        report(
            &on_failure,
            format!("could not start the worker thread: {e}"),
        );
    }
}

/// Runs `build` and hands the scene to `deliver`; on an error, or a panic inside `build`, sends
/// one [`GeometryFailure`] to `failures` and delivers nothing. Nothing here can panic.
pub fn run_build(
    build: impl FnOnce() -> Result<SceneMeshes, cad_kernel::KernelError>,
    deliver: impl FnOnce(SceneMeshes),
    failures: &FailureSink,
) {
    // `AssertUnwindSafe` is sound here: `build` is consumed by the call and owns everything it
    // touches, so after a panic nothing it left half-changed is ever seen again (the worker only
    // reports the failure and drops it).
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build));
    match outcome {
        Ok(Ok(scene)) => deliver(scene),
        Ok(Err(e)) => report(failures, e.to_string()),
        Err(_) => report(
            failures,
            "the geometry worker stopped unexpectedly".to_owned(),
        ),
    }
}

fn report(failures: &FailureSink, reason: String) {
    eprintln!("geometry: {reason}");
    // A closed sink means the window is gone; there is nobody left to tell.
    let _ = failures.unbounded_send(GeometryFailure { reason });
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

    fn sink() -> (
        FailureSink,
        futures::channel::mpsc::UnboundedReceiver<GeometryFailure>,
    ) {
        futures::channel::mpsc::unbounded()
    }

    #[test]
    fn a_good_build_is_delivered_and_reports_nothing() {
        let (tx, mut rx) = sink();
        let mut delivered = 0;
        run_build(build_box, |_| delivered += 1, &tx);
        assert_eq!(delivered, 1);
        drop(tx);
        assert!(rx.try_recv().is_err(), "no failure");
    }

    #[test]
    fn an_injected_error_reports_exactly_one_failure_and_delivers_nothing() {
        let (tx, mut rx) = sink();
        let mut delivered = 0;
        let fail = || {
            Err(cad_kernel::KernelError::Kernel {
                op: "tessellate",
                message: "injected".to_owned(),
            })
        };
        run_build(fail, |_| delivered += 1, &tx);
        assert_eq!(delivered, 0);
        drop(tx);
        let first = rx.try_recv().expect("one failure");
        assert!(first.reason.contains("injected"), "{first:?}");
        assert!(rx.try_recv().is_err(), "only one");
    }

    #[test]
    fn a_panic_in_the_build_is_a_failure_not_a_crash() {
        let (tx, mut rx) = sink();
        let mut delivered = 0;
        run_build(|| panic!("kernel bug"), |_| delivered += 1, &tx);
        assert_eq!(delivered, 0);
        drop(tx);
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_closed_sink_is_not_an_error() {
        let (tx, rx) = sink();
        drop(rx);
        run_build(
            || {
                Err(cad_kernel::KernelError::Kernel {
                    op: "x",
                    message: String::new(),
                })
            },
            |_| {},
            &tx,
        );
    }
}
