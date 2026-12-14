//! Closed-form expected volumes (mm³) for cases K1–K8 and K11.
//!
//! Geometry and coordinates are fixed in `docs/specs/kernel-benchmark.md`
//! ("Method and cases (task 1.5)"). The base box is `[0,A]×[0,B]×[0,C]` with
//! `A×B×C = 40×30×20` mm. Each function takes its dimensions explicitly so the
//! tests can probe limits; the `kN()` shorthands use the spec's dimensions.

use std::f64::consts::PI;

/// Base box size along x (mm).
pub const A: f64 = 40.0;
/// Base box size along y (mm).
pub const B: f64 = 30.0;
/// Base box size along z (mm).
pub const C: f64 = 20.0;

/// Cross-section area removed (convex edge) or added (concave edge) by a
/// constant-radius fillet of radius `r` on a 90° edge: `r²(1 − π/4)`.
pub fn fillet_corner_area(r: f64) -> f64 {
    r * r * (1.0 - PI / 4.0)
}

/// K1: box `a×b×c` with all 12 edges filleted at radius `r` (rolling ball,
/// spherical corners). Requires `0 ≤ r ≤ min(a,b,c)/2`.
pub fn fillet_box_all_edges(a: f64, b: f64, c: f64, r: f64) -> f64 {
    let (ai, bi, ci) = (a - 2.0 * r, b - 2.0 * r, c - 2.0 * r);
    ai * bi * ci
        + 2.0 * r * (ai * bi + bi * ci + ai * ci)
        + PI * r * r * (ai + bi + ci)
        + 4.0 / 3.0 * PI * r.powi(3)
}

/// K2: box minus a through-cylinder of radius `big_r` along z (height `c`).
pub fn through_hole(a: f64, b: f64, c: f64, big_r: f64) -> f64 {
    a * b * c - PI * big_r * big_r * c
}

/// Centroid offset used in K3: distance from the fillet's axis line (the
/// corner of the `r×r` square opposite the edge) to the centroid of the
/// removed spandrel `r²(1 − π/4)`, measured along either leg.
pub fn spandrel_centroid_from_axis(r: f64) -> f64 {
    r / (6.0 * (1.0 - PI / 4.0))
}

/// K3: K2, then fillet the circular edge where the hole meets the top face at
/// radius `r`. Pappus: removed volume = `2π·ρ̄·r²(1 − π/4)` with the spandrel
/// centroid at radius `ρ̄ = R + r − x̄`.
pub fn through_hole_top_fillet(a: f64, b: f64, c: f64, big_r: f64, r: f64) -> f64 {
    let rho = big_r + r - spandrel_centroid_from_axis(r);
    through_hole(a, b, c, big_r) - 2.0 * PI * rho * fillet_corner_area(r)
}

/// K4: box with the top face removed and shelled inward to wall thickness `t`.
pub fn shell_open_top(a: f64, b: f64, c: f64, t: f64) -> f64 {
    a * b * c - (a - 2.0 * t) * (b - 2.0 * t) * (c - t)
}

/// K5: symmetric chamfer of distance `d` on the 4 edges parallel to z.
pub fn chamfer_vertical_edges(a: f64, b: f64, c: f64, d: f64) -> f64 {
    a * b * c - 4.0 * (d * d / 2.0) * c
}

/// K6: rectangle `r ∈ [r1, r2]`, height `h`, revolved by `angle_rad` about z.
pub fn revolve_rect(r1: f64, r2: f64, h: f64, angle_rad: f64) -> f64 {
    0.5 * angle_rad * (r2 * r2 - r1 * r1) * h
}

/// K7: box minus `n` through-holes of radius `big_r` along z.
pub fn hole_pattern(a: f64, b: f64, c: f64, n: u32, big_r: f64) -> f64 {
    a * b * c - f64::from(n) * PI * big_r * big_r * c
}

/// K8a L-bracket dimensions (mm). Profile in the xz-plane, extruded along y.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LBracket {
    /// Horizontal leg length along x.
    pub leg_x: f64,
    /// Vertical leg height along z.
    pub leg_z: f64,
    /// Wall thickness of both legs.
    pub t: f64,
    /// Extrusion width along y.
    pub w: f64,
    /// Convex outer heel edge (at x=0, z=0) fillet radius.
    pub r_heel: f64,
    /// Concave inner edge (at x=t, z=t) fillet radius.
    pub r_inner: f64,
    /// Fillet radius on both convex edges of the horizontal leg's free end
    /// (x=leg_x, z=0 and z=t).
    pub r_end: f64,
}

impl LBracket {
    /// The spec's K8a bracket: 40×30 legs, t=5, w=20, heel r=8 (concentric
    /// with the inner r=3, i.e. a constant-thickness bend), end edges r=2.
    pub const SPEC: LBracket = LBracket {
        leg_x: 40.0,
        leg_z: 30.0,
        t: 5.0,
        w: 20.0,
        r_heel: 8.0,
        r_inner: 3.0,
        r_end: 2.0,
    };

    /// Volume before filleting.
    pub fn unfilleted_volume(&self) -> f64 {
        (self.leg_x * self.t + self.t * (self.leg_z - self.t)) * self.w
    }

    /// Exact volume after the four fillets (all edges are parallel to y, so
    /// each fillet changes the profile area by `±r²(1 − π/4)`).
    pub fn volume(&self) -> f64 {
        self.w
            * (self.unfilleted_volume() / self.w - fillet_corner_area(self.r_heel)
                + fillet_corner_area(self.r_inner)
                - 2.0 * fillet_corner_area(self.r_end))
    }
}

/// K8a expected volume.
pub fn l_bracket(l: &LBracket) -> f64 {
    l.volume()
}

/// K8b: box `a×b×c` with only the three edges meeting at the corner (0,0,0)
/// filleted at radius `r`; the vertex blend is a sphere octant. Removed:
/// `r²(1 − π/4)·(a + b + c − 3r) + r³(1 − π/6)`.
pub fn fillet_corner_three_edges(a: f64, b: f64, c: f64, r: f64) -> f64 {
    a * b * c - fillet_corner_area(r) * (a + b + c - 3.0 * r) - r.powi(3) * (1.0 - PI / 6.0)
}

/// Loose analytic bounds for a filleted solid: the volume must lie strictly
/// between the unfilleted solid with all convex material removed and with all
/// concave material added, i.e. `[base − removed_max, base + added_max]`.
/// For K8 these are reported alongside the exact closed forms.
pub fn bounds(base: f64, removed_max: f64, added_max: f64) -> (f64, f64) {
    (base - removed_max, base + added_max)
}

/// Shorthands with the spec dimensions.
pub fn k1() -> f64 {
    fillet_box_all_edges(A, B, C, 3.0)
}
pub fn k2() -> f64 {
    through_hole(A, B, C, 5.0)
}
pub fn k3() -> f64 {
    through_hole_top_fillet(A, B, C, 5.0, 1.0)
}
pub fn k4() -> f64 {
    shell_open_top(A, B, C, 2.0)
}
pub fn k5() -> f64 {
    chamfer_vertical_edges(A, B, C, 2.0)
}
pub fn k6a() -> f64 {
    revolve_rect(5.0, 10.0, 20.0, 2.0 * PI)
}
pub fn k6b() -> f64 {
    revolve_rect(5.0, 10.0, 20.0, PI / 2.0)
}
pub fn k7() -> f64 {
    hole_pattern(A, B, C, 5, 2.0)
}
pub fn k8a() -> f64 {
    l_bracket(&LBracket::SPEC)
}
pub fn k8b() -> f64 {
    fillet_corner_three_edges(A, B, C, 3.0)
}
/// K11b: base box ∪ `[20,60]×[0,30]×[0,20]` (four coplanar face pairs).
pub fn k11b() -> f64 {
    60.0 * B * C
}
/// K11c: base box − `[10,30]×[10,30]×[10,20]` (shares the top and back faces).
pub fn k11c() -> f64 {
    A * B * C - 20.0 * 20.0 * 10.0
}

/// K7 hole centers (x, y) in mm: pitch 7 along x, centered on the top face.
pub const K7_HOLE_CENTERS: [[f64; 2]; 5] = [
    [6.0, 15.0],
    [13.0, 15.0],
    [20.0, 15.0],
    [27.0, 15.0],
    [34.0, 15.0],
];

/// Expected volume by case id (`"K1"`, `"K6a"`, …), `None` for cases with no
/// volume target (K11a) or unknown ids. K9 and K10 reuse their source case's
/// value (`"K9a"` → K1, `"K9b"` → K3).
pub fn expected_volume(case: &str) -> Option<f64> {
    Some(match case {
        "K1" | "K9a" | "K9c" => k1(),
        "K2" => k2(),
        "K3" | "K9b" | "K9d" => k3(),
        "K4" => k4(),
        "K5" => k5(),
        "K6a" => k6a(),
        "K6b" => k6b(),
        "K7" => k7(),
        "K8a" => k8a(),
        "K8b" => k8b(),
        "K11b" => k11b(),
        "K11c" => k11c(),
        _ => return None,
    })
}

/// Nominal B-rep face count by case id (see the spec table). Kernels that
/// split periodic surfaces at seams may legitimately report more; adapters
/// record the kernel's count and note seam splits.
pub fn expected_faces(case: &str) -> Option<u32> {
    Some(match case {
        "K1" | "K9a" | "K9c" => 26,
        "K2" => 7,
        "K3" | "K9b" | "K9d" => 8,
        "K4" => 11,
        "K5" => 10,
        "K6a" => 4,
        "K6b" => 6,
        "K7" => 11,
        "K8a" => 12,
        "K8b" => 10,
        "K11b" => 6,
        "K11c" => 10,
        _ => return None,
    })
}
