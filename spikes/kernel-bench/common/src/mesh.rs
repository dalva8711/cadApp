//! Triangle-mesh measurements: signed volume, welding, watertightness, bounding box.
//!
//! All lengths are millimeters. Nothing here panics on bad input: out-of-range
//! indices and non-finite positions are counted or skipped, never indexed blindly.

use std::collections::HashMap;

/// An indexed triangle mesh. Triangles are counter-clockwise when seen from
/// outside (outward normals), so a correctly oriented closed mesh has
/// positive [`signed_volume`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    /// Vertex positions in millimeters.
    pub positions: Vec<[f64; 3]>,
    /// Triangles as indices into `positions`.
    pub indices: Vec<[u32; 3]>,
}

impl Mesh {
    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.indices.len()
    }

    /// Fetch the three corners of triangle `t`, or `None` if any index is out of range.
    pub fn triangle(&self, t: usize) -> Option<[[f64; 3]; 3]> {
        let tri = self.indices.get(t)?;
        Some([
            *self.positions.get(tri[0] as usize)?,
            *self.positions.get(tri[1] as usize)?,
            *self.positions.get(tri[2] as usize)?,
        ])
    }

    /// Number of triangles whose indices are out of range.
    pub fn invalid_triangle_count(&self) -> usize {
        let n = self.positions.len();
        self.indices
            .iter()
            .filter(|t| t.iter().any(|&i| i as usize >= n))
            .count()
    }

    /// Append another mesh (re-indexing its triangles). Useful for adapters
    /// that tessellate face by face.
    pub fn append(&mut self, other: &Mesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.indices.extend(
            other
                .indices
                .iter()
                .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
        );
    }
}

/// Signed volume in mm³ by the divergence theorem: `Σ p0 · (p1 × p2) / 6`.
///
/// Exact (up to floating-point rounding) for any closed, consistently oriented
/// mesh; positive when triangles face outward. Triangles with out-of-range
/// indices are skipped (see [`Mesh::invalid_triangle_count`]). Computed
/// relative to the first finite vertex, which is exact for closed meshes; for
/// open meshes the value is meaningless anyway, so always check [`watertight`].
pub fn signed_volume(mesh: &Mesh) -> f64 {
    // Kahan-compensated sum: meshes at 0.01 mm chordal tolerance can have
    // millions of triangles, and K10 compares volumes at 1e-9.
    // Measure relative to a vertex of the mesh: identical for closed meshes,
    // but avoids cancellation when the part sits far from the origin.
    let origin = mesh
        .positions
        .iter()
        .copied()
        .find(|p| p.iter().all(|c| c.is_finite()))
        .unwrap_or([0.0; 3]);
    let mut sum = 0.0f64;
    let mut comp = 0.0f64;
    for t in 0..mesh.indices.len() {
        let Some([p0, p1, p2]) = mesh.triangle(t) else {
            continue;
        };
        let (p0, p1, p2) = (sub(p0, origin), sub(p1, origin), sub(p2, origin));
        let term = dot(p0, cross(p1, p2));
        let y = term - comp;
        let s = sum + y;
        comp = (s - sum) - y;
        sum = s;
    }
    sum / 6.0
}

/// Total surface area in mm² (triangles with bad indices skipped).
pub fn surface_area(mesh: &Mesh) -> f64 {
    (0..mesh.indices.len())
        .filter_map(|t| mesh.triangle(t))
        .map(|[a, b, c]| 0.5 * norm(cross(sub(b, a), sub(c, a))))
        .sum()
}

/// Axis-aligned bounding box in mm.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    /// Edge lengths `max - min`.
    pub fn size(&self) -> [f64; 3] {
        sub(self.max, self.min)
    }

    /// True if `p` lies inside the box grown by `tol` on every side.
    pub fn contains(&self, p: [f64; 3], tol: f64) -> bool {
        (0..3).all(|k| p[k] >= self.min[k] - tol && p[k] <= self.max[k] + tol)
    }
}

/// Bounding box of all finite vertex positions, or `None` if there are none.
/// (All positions are considered, referenced or not.)
pub fn bbox(mesh: &Mesh) -> Option<Aabb> {
    let mut it = mesh
        .positions
        .iter()
        .filter(|p| p.iter().all(|c| c.is_finite()));
    let first = *it.next()?;
    let mut b = Aabb {
        min: first,
        max: first,
    };
    for p in it {
        for k in 0..3 {
            b.min[k] = b.min[k].min(p[k]);
            b.max[k] = b.max[k].max(p[k]);
        }
    }
    Some(b)
}

/// Merge vertices closer than `tol` mm and drop triangles that collapse
/// (two or more equal indices after merging).
///
/// B-rep tessellators usually emit one mesh per face, so vertices on shared
/// edges are duplicated; weld before calling [`watertight`]. Merging is greedy
/// and deterministic: each vertex snaps to the first earlier representative
/// within `tol` (Euclidean), searched through a hash grid of cell size `tol`.
/// With `tol <= 0` or non-finite `tol`, only bit-identical positions merge.
/// Non-finite positions are never merged. Unreferenced vertices are kept
/// (they do not affect volume or watertightness). Triangles with out-of-range
/// indices are passed through unchanged so [`watertight`] still reports them.
pub fn weld(mesh: &Mesh, tol: f64) -> Mesh {
    let exact = !(tol.is_finite() && tol > 0.0);
    let mut reps: Vec<[f64; 3]> = Vec::with_capacity(mesh.positions.len());
    let mut remap: Vec<u32> = Vec::with_capacity(mesh.positions.len());
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    let mut exact_map: HashMap<[u64; 3], u32> = HashMap::new();

    for &p in &mesh.positions {
        let finite = p.iter().all(|c| c.is_finite());
        let new_id = reps.len() as u32;
        let id = if !finite {
            reps.push(p);
            new_id
        } else if exact {
            let key = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
            *exact_map.entry(key).or_insert_with(|| {
                reps.push(p);
                new_id
            })
        } else {
            let cell = cell_of(p, tol);
            let mut found = None;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let key = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                        if let Some(list) = grid.get(&key) {
                            for &r in list {
                                if norm(sub(reps[r as usize], p)) <= tol {
                                    found = Some(r);
                                    break 'search;
                                }
                            }
                        }
                    }
                }
            }
            match found {
                Some(r) => r,
                None => {
                    reps.push(p);
                    grid.entry(cell).or_default().push(new_id);
                    new_id
                }
            }
        };
        remap.push(id);
    }

    let n = remap.len();
    let indices = mesh
        .indices
        .iter()
        .filter_map(|t| {
            if t.iter().any(|&i| i as usize >= n) {
                // Keep out-of-range triangles visible to `watertight`, but shift
                // them past the new vertex range so they stay out of range.
                let past = reps.len() as u32;
                return Some(t.map(|i| past.saturating_add(i)));
            }
            let m = t.map(|i| remap[i as usize]);
            (m[0] != m[1] && m[1] != m[2] && m[0] != m[2]).then_some(m)
        })
        .collect();
    Mesh {
        positions: reps,
        indices,
    }
}

fn cell_of(p: [f64; 3], tol: f64) -> [i64; 3] {
    // `as` saturates for huge values, so this never panics.
    p.map(|c| (c / tol).floor() as i64)
}

/// Result of [`watertight`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WatertightReport {
    /// Distinct undirected edges.
    pub edges: usize,
    /// Edges used by exactly one triangle (holes, cracks, T-junctions).
    pub boundary_edges: usize,
    /// Edges used by three or more triangles.
    pub non_manifold_edges: usize,
    /// Edges used by exactly two triangles that traverse it in the same
    /// direction (a flipped neighbor).
    pub inconsistent_edges: usize,
    /// Triangles with a repeated vertex index (zero area by construction).
    pub degenerate_triangles: usize,
    /// Triangles with an out-of-range index (ignored by the edge census).
    pub invalid_triangles: usize,
}

impl WatertightReport {
    /// Closed, 2-manifold and consistently oriented: every undirected edge is
    /// used by exactly two triangles in opposite directions, no degenerate or
    /// invalid triangles, and at least one edge.
    pub fn is_watertight(&self) -> bool {
        self.edges > 0
            && self.boundary_edges == 0
            && self.non_manifold_edges == 0
            && self.inconsistent_edges == 0
            && self.degenerate_triangles == 0
            && self.invalid_triangles == 0
    }
}

/// Edge census of a mesh, purely topological (by index). Weld first with
/// [`weld`] if the mesh may contain duplicated vertices.
pub fn watertight(mesh: &Mesh) -> WatertightReport {
    let n = mesh.positions.len();
    let mut report = WatertightReport::default();
    // key = (min, max); value = (uses as min->max, uses as max->min)
    let mut census: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    for t in &mesh.indices {
        if t.iter().any(|&i| i as usize >= n) {
            report.invalid_triangles += 1;
            continue;
        }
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

/// An axis-aligned box mesh (8 vertices, 12 outward triangles). Fixture for
/// tests and adapters' sanity checks.
pub fn box_mesh(min: [f64; 3], max: [f64; 3]) -> Mesh {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let positions = vec![
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    let indices = vec![
        [0, 2, 1],
        [0, 3, 2], // bottom (-z)
        [4, 5, 6],
        [4, 6, 7], // top (+z)
        [0, 1, 5],
        [0, 5, 4], // front (-y)
        [2, 3, 7],
        [2, 7, 6], // back (+y)
        [1, 2, 6],
        [1, 6, 5], // right (+x)
        [3, 0, 4],
        [3, 4, 7], // left (-x)
    ];
    Mesh { positions, indices }
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
