use kernel_bench_common::{bbox, box_mesh, signed_volume, surface_area, watertight, weld, Mesh};

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

/// Regular tetrahedron with edge 2√2 (alternate corners of the cube [-1,1]³).
/// Volume = edge³ / (6√2) = 8/3.
fn regular_tetra() -> Mesh {
    Mesh {
        positions: vec![
            [1.0, 1.0, 1.0],
            [1.0, -1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
        ],
        // Each face listed CCW seen from outside (opposite vertex behind it).
        indices: vec![[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]],
    }
}

/// Cube with each face owning its own 4 vertices (24 vertices), like a
/// per-face B-rep tessellation; optional jitter on the duplicates.
fn per_face_cube(s: f64, jitter: f64) -> Mesh {
    let welded = box_mesh([0.0; 3], [s; 3]);
    let mut m = Mesh::default();
    for (k, pair) in welded.indices.chunks(2).enumerate() {
        let mut local = Vec::new();
        let mut tris = Vec::new();
        for t in pair {
            let mut tri = [0u32; 3];
            for (j, &i) in t.iter().enumerate() {
                let pos = local.iter().position(|&g| g == i).unwrap_or_else(|| {
                    local.push(i);
                    local.len() - 1
                });
                tri[j] = (m.positions.len() + pos) as u32;
            }
            tris.push(tri);
        }
        for (n, &g) in local.iter().enumerate() {
            let mut p = welded.positions[g as usize];
            let e = jitter * (((k * 4 + n) % 3) as f64 - 1.0);
            p[0] += e;
            p[2] -= e;
            m.positions.push(p);
        }
        m.indices.extend(tris);
    }
    m
}

#[test]
fn cube_exact_volume_and_watertight() {
    let m = box_mesh([0.0; 3], [40.0, 30.0, 20.0]);
    assert_eq!(signed_volume(&m), 24_000.0); // small integers: exact in f64
    let r = watertight(&m);
    assert!(r.is_watertight(), "{r:?}");
    assert_eq!(r.edges, 18); // 12 box edges + 6 face diagonals
    assert!(close(
        surface_area(&m),
        2.0 * (1200.0 + 600.0 + 800.0),
        1e-15
    ));
}

#[test]
fn regular_tetra_exact_volume_and_watertight() {
    let m = regular_tetra();
    assert!(
        close(signed_volume(&m), 8.0 / 3.0, 1e-15),
        "{}",
        signed_volume(&m)
    );
    let r = watertight(&m);
    assert!(r.is_watertight(), "{r:?}");
    assert_eq!(r.edges, 6);
}

#[test]
fn volume_is_translation_invariant_for_closed_mesh() {
    let m = box_mesh([1000.0, -500.0, 250.0], [1040.0, -470.0, 270.0]);
    assert!(close(signed_volume(&m), 24_000.0, 1e-12));
}

#[test]
fn inverted_mesh_has_negative_volume_but_is_consistent() {
    let mut m = regular_tetra();
    for t in &mut m.indices {
        t.swap(1, 2);
    }
    assert!(close(signed_volume(&m), -8.0 / 3.0, 1e-15));
    // Globally inverted is still consistently oriented: volume sign catches it.
    assert!(watertight(&m).is_watertight());
}

#[test]
fn cube_with_deleted_triangle_is_not_watertight() {
    let mut m = box_mesh([0.0; 3], [40.0, 30.0, 20.0]);
    m.indices.remove(5);
    let r = watertight(&m);
    assert!(!r.is_watertight());
    assert_eq!(r.boundary_edges, 3, "{r:?}");
    assert_eq!(r.inconsistent_edges, 0);
    assert_eq!(r.non_manifold_edges, 0);
}

#[test]
fn flipped_triangle_is_inconsistent() {
    let mut m = box_mesh([0.0; 3], [40.0, 30.0, 20.0]);
    m.indices[7].swap(0, 1);
    let r = watertight(&m);
    assert!(!r.is_watertight());
    assert_eq!(r.inconsistent_edges, 3, "{r:?}");
    assert_eq!(r.boundary_edges, 0);
}

#[test]
fn duplicated_triangle_is_non_manifold() {
    let mut m = box_mesh([0.0; 3], [1.0; 3]);
    let t = m.indices[0];
    m.indices.push(t);
    let r = watertight(&m);
    assert!(!r.is_watertight());
    assert_eq!(r.non_manifold_edges, 3, "{r:?}");
}

#[test]
fn bad_indices_and_degenerates_do_not_panic() {
    let mut m = box_mesh([0.0; 3], [1.0; 3]);
    m.indices.push([0, 0, 1]);
    m.indices.push([0, 1, 99]);
    let r = watertight(&m);
    assert_eq!(r.degenerate_triangles, 1);
    assert_eq!(r.invalid_triangles, 1);
    assert!(!r.is_watertight());
    assert!(close(signed_volume(&m), 1.0, 1e-15)); // invalid skipped, degenerate adds 0
    assert_eq!(m.invalid_triangle_count(), 1);
    let w = weld(&m, 1e-5);
    assert_eq!(watertight(&w).invalid_triangles, 1);
    assert_eq!(watertight(&w).degenerate_triangles, 0); // dropped by weld
                                                        // Empty and NaN meshes.
    assert_eq!(signed_volume(&Mesh::default()), 0.0);
    assert!(!watertight(&Mesh::default()).is_watertight());
    assert!(bbox(&Mesh::default()).is_none());
    let nan = Mesh {
        positions: vec![[f64::NAN; 3]; 3],
        indices: vec![[0, 1, 2]],
    };
    assert!(signed_volume(&nan).is_nan());
    assert!(bbox(&nan).is_none());
    let _ = weld(&nan, 1e-5);
    let _ = weld(&m, f64::NAN);
    let _ = weld(&m, 1e300);
}

#[test]
fn per_face_cube_needs_weld() {
    let m = per_face_cube(10.0, 0.0);
    assert_eq!(m.positions.len(), 24);
    assert!(close(signed_volume(&m), 1000.0, 1e-14));
    let before = watertight(&m);
    assert!(!before.is_watertight());
    assert_eq!(before.boundary_edges, 24);
    for tol in [0.0, 1e-5] {
        let w = weld(&m, tol);
        assert_eq!(w.positions.len(), 8, "tol {tol}");
        assert!(watertight(&w).is_watertight());
        assert!(close(signed_volume(&w), 1000.0, 1e-14));
    }
}

#[test]
fn weld_merges_jittered_duplicates_within_tolerance_only() {
    let m = per_face_cube(10.0, 1e-7);
    let w = weld(&m, 1e-5);
    assert_eq!(w.positions.len(), 8);
    assert!(watertight(&w).is_watertight());
    assert!(close(signed_volume(&w), 1000.0, 1e-6));
    // Jitter larger than the weld tolerance stays split (a genuine crack).
    let m = per_face_cube(10.0, 1e-3);
    assert!(!watertight(&weld(&m, 1e-5)).is_watertight());
}

#[test]
fn weld_drops_collapsed_sliver() {
    // Two triangles; the second has two corners 1e-7 apart → collapses.
    let m = Mesh {
        positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1e-7, 0.0]],
        indices: vec![[0, 1, 2], [1, 3, 2]],
    };
    let w = weld(&m, 1e-5);
    assert_eq!(w.indices, vec![[0, 1, 2]]);
}

#[test]
fn bbox_contains_all_vertices() {
    let m = regular_tetra();
    let b = bbox(&m).expect("non-empty");
    assert_eq!(b.min, [-1.0; 3]);
    assert_eq!(b.max, [1.0; 3]);
    assert_eq!(b.size(), [2.0; 3]);
    assert!(m.positions.iter().all(|&p| b.contains(p, 0.0)));
}

#[test]
fn append_reindexes() {
    let mut a = box_mesh([0.0; 3], [1.0; 3]);
    a.append(&box_mesh([5.0; 3], [7.0; 3]));
    assert!(close(signed_volume(&a), 9.0, 1e-15));
    assert!(watertight(&a).is_watertight()); // two disjoint closed shells
}
