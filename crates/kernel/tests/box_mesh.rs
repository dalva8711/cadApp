//! Task 1.22: geometric correctness of `make_box` + `tessellate`.

mod common;

use cad_kernel::{KernelError, MAX_LENGTH_MM, MIN_LENGTH_MM, make_box, tessellate};

/// Sizes whose extents are exact in `f32`, so the mesh volume can be compared with `dx·dy·dz`
/// itself, plus the extremes of the accepted range.
const SIZES: &[[f64; 3]] = &[
    [40.0, 30.0, 20.0],
    [1.0, 1.0, 1.0],
    [12.5, 0.25, 7.0],
    [MIN_LENGTH_MM, MIN_LENGTH_MM, MIN_LENGTH_MM],
    [MAX_LENGTH_MM, MAX_LENGTH_MM, MAX_LENGTH_MM],
    [MIN_LENGTH_MM, MAX_LENGTH_MM, 1.0],
];

#[test]
fn box_mesh_is_watertight_with_exact_volume_bbox_and_outward_normals() {
    for &[dx, dy, dz] in SIZES {
        for tol in [0.001, 0.01, 1.0, 10.0] {
            let solid = make_box(dx, dy, dz).unwrap();
            let mesh = tessellate(&solid, tol).unwrap();
            if let Err(why) = common::check_box_mesh(&mesh, dx, dy, dz) {
                panic!("box {dx}×{dy}×{dz} at tol {tol}: {why}");
            }
        }
    }
}

#[test]
fn mesh_volume_matches_dx_dy_dz_within_1e_9_relative() {
    let (dx, dy, dz) = (40.0, 30.0, 20.0);
    let mesh = tessellate(&make_box(dx, dy, dz).unwrap(), 0.01).unwrap();
    let v = common::signed_volume(&mesh);
    let expected = dx * dy * dz;
    assert!((v - expected).abs() <= 1e-9 * expected, "{v} vs {expected}");
}

#[test]
fn brep_volume_matches_dx_dy_dz_within_1e_9_relative() {
    // B-rep volume is the correctness reference (measurement-review.md H1-H3): it has no f32
    // rounding, so it must match for extents that aren't exact in f32 too.
    for [dx, dy, dz] in [[40.3, 29.7, 0.1], [1e-3, 1e4, 3.3], [123.456, 7.89, 0.012]] {
        let v = make_box(dx, dy, dz).unwrap().volume_mm3();
        let expected = dx * dy * dz;
        assert!(
            (v - expected).abs() <= 1e-9 * expected,
            "{dx}×{dy}×{dz}: {v} vs {expected}"
        );
    }
}

#[test]
fn invalid_extents_return_invalid_input() {
    let bad = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        -0.0,
        -1.0,
        -f64::MAX,
        f64::MIN_POSITIVE,
        f64::MIN_POSITIVE / 4.0, // subnormal
        1e-7,                    // OCCT's Precision::Confusion(), below our modeling minimum
        MIN_LENGTH_MM * 0.999,
        MAX_LENGTH_MM * 1.001,
        1e300,
        f64::MAX,
    ];
    for v in bad {
        for (i, args) in [[v, 1.0, 1.0], [1.0, v, 1.0], [1.0, 1.0, v]]
            .into_iter()
            .enumerate()
        {
            let err = make_box(args[0], args[1], args[2]).unwrap_err();
            let want = ["dx", "dy", "dz"][i];
            assert!(
                matches!(err, KernelError::InvalidInput { param, .. } if param == want),
                "{args:?}: {err}"
            );
        }
    }
}

#[test]
fn mesh_is_send_and_errors_are_displayable() {
    fn is_send<T: Send + Sync + 'static>() {}
    is_send::<cad_kernel::Mesh>();
    is_send::<KernelError>();
    let msg = make_box(f64::NAN, 1.0, 1.0).unwrap_err().to_string();
    assert!(msg.contains("dx") && msg.contains("finite"), "{msg}");
}
