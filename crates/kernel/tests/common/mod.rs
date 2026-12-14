//! Mesh checks for the kernel's integration tests, ported from the kernel benchmark harness
//! (`spikes/kernel-bench/common/src/mesh.rs`, reviewed in `docs/specs/measurement-review.md`).
//! Lengths are millimeters; all arithmetic is in `f64`.

#![allow(dead_code, clippy::cast_possible_truncation, clippy::unwrap_used)]

use cad_kernel::Mesh;
use std::collections::HashMap;

/// Corners of every triangle, in `f64`. Panics on a bad index, which `tessellate` rules out.
pub fn triangles(mesh: &Mesh) -> Vec<[[f64; 3]; 3]> {
    let (tris, _) = mesh.indices.as_chunks::<3>();
    tris.iter()
        .map(|t| t.map(|i| mesh.positions[i as usize].map(f64::from)))
        .collect()
}

/// Signed volume in mm³ by the divergence theorem (`Σ p0 · (p1 × p2) / 6`), Kahan-summed and
/// measured relative to the first vertex. Positive for a closed mesh whose triangles face outward.
pub fn signed_volume(mesh: &Mesh) -> f64 {
    let Some(origin) = mesh.positions.first().map(|p| p.map(f64::from)) else {
        return 0.0;
    };
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for [p0, p1, p2] in triangles(mesh) {
        let term = dot(sub(p0, origin), cross(sub(p1, origin), sub(p2, origin)));
        let y = term - comp;
        let s = sum + y;
        comp = (s - sum) - y;
        sum = s;
    }
    sum / 6.0
}

/// Axis-aligned bounding box `(min, max)` of all positions.
pub fn bbox(mesh: &Mesh) -> ([f64; 3], [f64; 3]) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in &mesh.positions {
        for k in 0..3 {
            min[k] = min[k].min(f64::from(p[k]));
            max[k] = max[k].max(f64::from(p[k]));
        }
    }
    (min, max)
}

/// Edge census after welding bit-identical positions (the kernel emits one vertex set per B-rep
/// face, and shared corners come from the same B-rep vertex, so they are bit-identical).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct WatertightReport {
    /// Distinct undirected edges.
    pub edges: usize,
    /// Edges used by exactly one triangle.
    pub boundary_edges: usize,
    /// Edges used by three or more triangles.
    pub non_manifold_edges: usize,
    /// Edges used twice in the same direction (a flipped neighbor).
    pub inconsistent_edges: usize,
    /// Triangles with a repeated vertex after welding.
    pub degenerate_triangles: usize,
}

impl WatertightReport {
    /// Closed, 2-manifold and consistently oriented.
    pub fn is_watertight(&self) -> bool {
        self.edges > 0
            && self.boundary_edges == 0
            && self.non_manifold_edges == 0
            && self.inconsistent_edges == 0
            && self.degenerate_triangles == 0
    }
}

/// Weld by exact position, then count how each undirected edge is used.
pub fn watertight(mesh: &Mesh) -> WatertightReport {
    let mut ids: HashMap<[u32; 3], u32> = HashMap::new();
    let remap: Vec<u32> = mesh
        .positions
        .iter()
        .map(|p| {
            let next = u32::try_from(ids.len()).unwrap();
            *ids.entry(p.map(f32::to_bits)).or_insert(next)
        })
        .collect();

    let mut report = WatertightReport::default();
    let mut census: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    let (tris, _) = mesh.indices.as_chunks::<3>();
    for t in tris {
        let t = t.map(|i| remap[i as usize]);
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            report.degenerate_triangles += 1;
            continue;
        }
        for k in 0..3 {
            let (u, v) = (t[k], t[(k + 1) % 3]);
            let e = census.entry((u.min(v), u.max(v))).or_insert((0, 0));
            if u < v {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        }
    }
    report.edges = census.len();
    for &(fwd, back) in census.values() {
        match fwd + back {
            1 => report.boundary_edges += 1,
            2 if fwd == 1 => {}
            2 => report.inconsistent_edges += 1,
            _ => report.non_manifold_edges += 1,
        }
    }
    report
}

pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// `x` rounded to `f32` and back: the precision a [`Mesh`] position has.
pub fn as_f32(x: f64) -> f64 {
    f64::from(x as f32)
}

/// Check every geometric property of a box mesh `dx × dy × dz` with a corner at the origin.
/// Returns a description of the first failure.
pub fn check_box_mesh(mesh: &Mesh, dx: f64, dy: f64, dz: f64) -> Result<(), String> {
    let report = watertight(mesh);
    if !report.is_watertight() {
        return Err(format!("not watertight: {report:?}"));
    }

    // Volume: exact up to f64 rounding against the f32 extents the mesh actually holds.
    let expected = as_f32(dx) * as_f32(dy) * as_f32(dz);
    let v = signed_volume(mesh);
    if (v - expected).abs() > 1e-9 * expected {
        return Err(format!(
            "signed volume {v} vs {expected} (rel {:e})",
            (v - expected).abs() / expected
        ));
    }

    // Bounding box: exactly [0, (dx, dy, dz)] at f32 precision.
    let (min, max) = bbox(mesh);
    let want_max = [as_f32(dx), as_f32(dy), as_f32(dz)];
    for k in 0..3 {
        if min[k].abs() > 0.0 || (max[k] - want_max[k]).abs() > 0.0 {
            return Err(format!("bbox {min:?}..{max:?}, want 0..{want_max:?}"));
        }
    }

    // Normals: unit length, agree with the triangle's winding, and point away from the center.
    let center = [as_f32(dx) / 2.0, as_f32(dy) / 2.0, as_f32(dz) / 2.0];
    let (tris, _) = mesh.indices.as_chunks::<3>();
    for (t, idx) in triangles(mesh).iter().zip(tris) {
        let geo = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let centroid = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let outward = sub(centroid, center);
        if dot(geo, outward) <= 0.0 {
            return Err(format!("triangle {t:?} winds inward"));
        }
        for &i in idx {
            let n = mesh.normals[i as usize].map(f64::from);
            if (norm(n) - 1.0).abs() > 1e-6 {
                return Err(format!("normal {n:?} is not unit length"));
            }
            if dot(n, geo) <= 0.0 || dot(n, outward) <= 0.0 {
                return Err(format!("normal {n:?} points inward on {t:?}"));
            }
        }
    }
    Ok(())
}
