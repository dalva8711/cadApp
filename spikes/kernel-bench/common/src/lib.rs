//! Kernel-agnostic harness for the Phase 1 kernel bake-off (Spike B, task 1.5).
//!
//! Throwaway spike code; the method is specified in
//! `docs/specs/kernel-benchmark.md` ("Method and cases (task 1.5)").
//!
//! Adapter flow per case:
//! 1. build the solid inside [`run_case`] (or [`run_case_isolated`] for cases
//!    that may abort), timing the operation with [`time_median`];
//! 2. tessellate at [`tol::CHORDAL_TOL_MM`] into a [`Mesh`];
//! 3. [`check_mesh`] → [`Row::from_mesh`], then fill `faces`, `edges`,
//!    `op_ms_median`, `tess_ms`, `brep_volume` and notes;
//! 4. [`write_results`] to `spikes/kernel-bench/results/<kernel>.jsonl`.

pub mod analytic;
pub mod mesh;
pub mod row;
pub mod run;

pub use mesh::{
    bbox, box_mesh, signed_volume, surface_area, watertight, weld, Aabb, Mesh, WatertightReport,
};
pub use row::{
    case_base, check_mesh, check_mesh_with, read_jsonl, results_dir, write_jsonl, write_results,
    MeshCheck, Row, Status,
};
pub use run::{
    child_case, emit_child_row, run_case, run_case_isolated, run_case_isolated_with, time_median,
    CHILD_FLAG,
};

/// Benchmark tolerances (all lengths in mm).
pub mod tol {
    /// Max relative volume error for a `pass` (mesh volume vs analytic).
    pub const VOLUME_REL_TOL: f64 = 1e-3;
    /// Tessellation chordal (sag) tolerance every adapter must request.
    pub const CHORDAL_TOL_MM: f64 = 0.01;
    /// Angular tessellation tolerance where a kernel needs one (radians, ≈ 5.7°).
    pub const ANGULAR_TOL_RAD: f64 = 0.1;
    /// K10: max relative difference between two runs of the same case.
    pub const DETERMINISM_REL_TOL: f64 = 1e-9;
    /// Default vertex-weld distance before the watertight check. Far below
    /// the chordal tolerance, far above f64 noise at 40 mm scale.
    pub const WELD_TOL_MM: f64 = 1e-5;

    /// `|measured − expected| / |expected|`; `+∞` if `expected` is 0 and
    /// `measured` is not, NaN propagates (and fails every `<=` check).
    pub fn rel_err(measured: f64, expected: f64) -> f64 {
        let d = (measured - expected).abs();
        if expected == 0.0 {
            // Exact zero is the only sentinel here; not a tolerance comparison.
            if d == 0.0 {
                0.0
            } else {
                f64::INFINITY
            }
        } else {
            d / expected.abs()
        }
    }

    /// Volume check used for `pass`.
    pub fn volume_ok(measured: f64, expected: f64) -> bool {
        rel_err(measured, expected) <= VOLUME_REL_TOL
    }

    /// K10 determinism check for one scalar (volume): `rel_err ≤ 1e-9`.
    pub fn deterministic(a: f64, b: f64) -> bool {
        rel_err(a, b) <= DETERMINISM_REL_TOL
    }
}
