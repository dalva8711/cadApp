//! Each closed form is checked against an independent computation: a limit,
//! a hand-computed literal, a different decomposition, or numeric
//! integration by slices.

use std::f64::consts::PI;

use kernel_bench_common::analytic::{self, LBracket, A, B, C};
use kernel_bench_common::tol::rel_err;

fn assert_rel(got: f64, want: f64, rel: f64, what: &str) {
    let e = rel_err(got, want);
    assert!(
        e <= rel,
        "{what}: got {got}, want {want}, rel_err {e:e} > {rel:e}"
    );
}

/// Composite Simpson over [lo, hi] with `n` (even) intervals.
fn simpson(lo: f64, hi: f64, n: usize, f: impl Fn(f64) -> f64) -> f64 {
    let h = (hi - lo) / n as f64;
    let mut s = f(lo) + f(hi);
    for i in 1..n {
        s += f(lo + i as f64 * h) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    s * h / 3.0
}

/// Depth into a rounded end zone of width r at either end of [0, len].
fn end_depth(z: f64, len: f64, r: f64) -> f64 {
    (r - z).max(z - (len - r)).max(0.0)
}

#[test]
fn k1_limits_and_occt_value() {
    assert_rel(
        analytic::fillet_box_all_edges(A, B, C, 0.0),
        A * B * C,
        0.0,
        "K1 r=0",
    );
    assert_rel(
        analytic::fillet_box_all_edges(A, B, C, 1e-9),
        A * B * C,
        1e-12,
        "K1 r→0",
    );
    // Measured exactly by OCCT (both wrappers) in task 1.4.
    assert_rel(analytic::k1(), 23_340.849375, 1e-10, "K1 r=3 vs OCCT");
    // A cube of side 2r fully rounded is a sphere.
    assert_rel(
        analytic::fillet_box_all_edges(6.0, 6.0, 6.0, 3.0),
        4.0 / 3.0 * PI * 27.0,
        1e-14,
        "K1 sphere",
    );
}

#[test]
fn k1_by_slices() {
    let r = 3.0;
    let (ai, bi) = (A - 2.0 * r, B - 2.0 * r);
    let v = simpson(0.0, C, 400_000, |z| {
        let d = end_depth(z, C, r);
        let rho = (r * r - d * d).max(0.0).sqrt();
        ai * bi + 2.0 * rho * (ai + bi) + PI * rho * rho
    });
    assert_rel(analytic::k1(), v, 1e-7, "K1 slices");
}

#[test]
fn k2_literal() {
    assert_rel(
        analytic::through_hole(A, B, C, 0.0),
        A * B * C,
        0.0,
        "K2 R=0",
    );
    // 24000 − 25π·20 = 24000 − 1570.7963267949
    assert_rel(analytic::k2(), 22_429.203_673_205_1, 1e-12, "K2 literal");
}

#[test]
fn k3_pappus_vs_radial_integration() {
    let (big_r, r) = (5.0, 1.0);
    // Removed depth at radius ρ ∈ [R, R+r] under the fillet arc centered at
    // (R + r, C − r): depth = r − sqrt(r² − (R + r − ρ)²).
    let removed = simpson(big_r, big_r + r, 400_000, |rho| {
        let u = big_r + r - rho;
        2.0 * PI * rho * (r - (r * r - u * u).max(0.0).sqrt())
    });
    assert_rel(analytic::k3(), analytic::k2() - removed, 1e-9, "K3 radial");
    assert_rel(
        analytic::through_hole_top_fillet(A, B, C, 5.0, 0.0),
        analytic::k2(),
        0.0,
        "K3 r=0",
    );
    // Spandrel centroid: r²(1−π/4) region between the square corner and the
    // quarter circle; from the axis it sits at r/(6(1−π/4)) ≈ 0.7766 r.
    assert_rel(
        analytic::spandrel_centroid_from_axis(1.0),
        0.776_6,
        1e-4,
        "x̄",
    );
    assert!(analytic::k3() < analytic::k2());
}

#[test]
fn k4_wall_decomposition() {
    let t = 2.0;
    let bottom = A * B * t;
    let long_walls = 2.0 * A * t * (C - t);
    let short_walls = 2.0 * (B - 2.0 * t) * t * (C - t);
    assert_rel(
        analytic::k4(),
        bottom + long_walls + short_walls,
        1e-15,
        "K4 walls",
    );
    assert_rel(analytic::k4(), 7_152.0, 0.0, "K4 literal");
}

#[test]
fn k5_octagon_shoelace() {
    let d = 2.0;
    let poly = [
        [d, 0.0],
        [A - d, 0.0],
        [A, d],
        [A, B - d],
        [A - d, B],
        [d, B],
        [0.0, B - d],
        [0.0, d],
    ];
    let area = shoelace(&poly);
    assert_rel(analytic::k5(), area * C, 1e-15, "K5 shoelace");
    assert_rel(analytic::k5(), 23_840.0, 0.0, "K5 literal");
}

#[test]
fn k6_pappus() {
    // Area 5×20 at centroid radius 7.5.
    let full = 2.0 * PI * 7.5 * 100.0;
    assert_rel(analytic::k6a(), full, 1e-15, "K6a");
    assert_rel(analytic::k6b(), full / 4.0, 1e-15, "K6b");
}

#[test]
fn k7_consistency() {
    assert_rel(
        analytic::hole_pattern(A, B, C, 1, 5.0),
        analytic::k2(),
        1e-15,
        "K7 n=1 = K2",
    );
    assert_rel(analytic::k7(), 24_000.0 - 400.0 * PI, 1e-15, "K7 literal");
    // Holes fit: ≥ 2 mm wall to the box sides, ≥ 3 mm ligament between holes.
    let c = analytic::K7_HOLE_CENTERS;
    for w in c.windows(2) {
        assert!(w[1][0] - w[0][0] - 4.0 >= 3.0 - 1e-12);
    }
    assert!(c[0][0] - 2.0 >= 2.0 - 1e-12 && A - c[4][0] - 2.0 >= 2.0 - 1e-12);
    assert!(c.iter().all(|p| (p[1] - B / 2.0).abs() < 1e-12));
}

#[test]
fn k8a_profile_shoelace() {
    let l = LBracket::SPEC;
    assert_rel(l.unfilleted_volume(), 6_500.0, 0.0, "K8a base");
    // Profile (x, z), CCW, arcs sampled densely.
    let mut p: Vec<[f64; 2]> = Vec::new();
    let arc = |p: &mut Vec<[f64; 2]>, c: [f64; 2], r: f64, a0: f64, a1: f64| {
        let n = 20_000;
        for i in 0..=n {
            let a = (a0 + (a1 - a0) * i as f64 / n as f64).to_radians();
            p.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
        }
    };
    arc(&mut p, [38.0, 2.0], 2.0, -90.0, 0.0); // end, bottom edge (convex)
    arc(&mut p, [38.0, 3.0], 2.0, 0.0, 90.0); // end, top edge (convex)
    arc(&mut p, [8.0, 8.0], 3.0, -90.0, -180.0); // inner (concave), CW
    p.push([5.0, 30.0]);
    p.push([0.0, 30.0]);
    arc(&mut p, [8.0, 8.0], 8.0, 180.0, 270.0); // heel (convex)
    let v = shoelace(&p) * l.w;
    assert_rel(analytic::k8a(), v, 1e-7, "K8a shoelace");
    // Bounds: fillets change the profile by at most the corner squares.
    let (lo, hi) = analytic::bounds(6_500.0, l.w * (64.0 + 2.0 * 4.0), l.w * 9.0);
    assert!(lo < analytic::k8a() && analytic::k8a() < hi);
}

#[test]
fn k8b_by_slices() {
    let r = 3.0;
    let v = simpson(0.0, C, 400_000, |z| {
        if z >= r {
            A * B - analytic::fillet_corner_area(r)
        } else {
            let dz = r - z;
            let rho = (r * r - dz * dz).max(0.0).sqrt();
            let e = r - rho;
            (A - e) * (B - e) - analytic::fillet_corner_area(rho)
        }
    });
    assert_rel(analytic::k8b(), v, 1e-8, "K8b slices");
    assert_rel(
        analytic::fillet_corner_three_edges(A, B, C, 0.0),
        A * B * C,
        0.0,
        "K8b r=0",
    );
    // One corner of K1's removal: K8b removes less than K1 and more than 0.
    assert!(analytic::k1() < analytic::k8b() && analytic::k8b() < A * B * C);
}

#[test]
fn k11_literals() {
    assert_rel(analytic::k11b(), 36_000.0, 0.0, "K11b");
    assert_rel(analytic::k11c(), 20_000.0, 0.0, "K11c");
}

#[test]
fn expected_volume_lookup() {
    assert_eq!(analytic::expected_volume("K1"), Some(analytic::k1()));
    assert_eq!(analytic::expected_volume("K9b"), Some(analytic::k3()));
    assert_eq!(analytic::expected_volume("K11a"), None);
    assert_eq!(analytic::expected_volume("nope"), None);
    for id in [
        "K1", "K2", "K3", "K4", "K5", "K6a", "K6b", "K7", "K8a", "K8b", "K11b", "K11c",
    ] {
        let v = analytic::expected_volume(id).unwrap();
        assert!(v.is_finite() && v > 0.0, "{id}");
        assert!(analytic::expected_faces(id).is_some(), "{id}");
    }
}

fn shoelace(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}
