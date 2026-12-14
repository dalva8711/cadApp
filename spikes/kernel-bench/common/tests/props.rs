use std::f64::consts::PI;

use kernel_bench_common::{bbox, box_mesh, signed_volume, watertight, weld, Mesh};
use proptest::prelude::*;

/// Closed n-gon prism (polygonal cylinder) about the z axis, outward CCW.
/// Exact volume: (n/2)·sin(2π/n)·R²·h.
fn prism(n: u32, r: f64, h: f64, off: [f64; 3]) -> Mesh {
    let mut p = Vec::new();
    for z in [0.0, h] {
        for i in 0..n {
            let a = 2.0 * PI * f64::from(i) / f64::from(n);
            p.push([off[0] + r * a.cos(), off[1] + r * a.sin(), off[2] + z]);
        }
    }
    p.push([off[0], off[1], off[2]]); // bottom center 2n
    p.push([off[0], off[1], off[2] + h]); // top center 2n+1
    let (bc, tc) = (2 * n, 2 * n + 1);
    let mut t = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        t.push([bc, j, i]);
        t.push([tc, n + i, n + j]);
        t.push([i, j, n + j]);
        t.push([i, n + j, n + i]);
    }
    Mesh {
        positions: p,
        indices: t,
    }
}

fn coord() -> impl Strategy<Value = f64> {
    -1000.0..1000.0f64
}

proptest! {
    #[test]
    fn box_volume_watertight_bbox(
        x in coord(), y in coord(), z in coord(),
        a in 0.01..200.0f64, b in 0.01..200.0f64, c in 0.01..200.0f64,
    ) {
        let m = box_mesh([x, y, z], [x + a, y + b, z + c]);
        let v = signed_volume(&m);
        prop_assert!(v > 0.0);
        prop_assert!((v - a * b * c).abs() <= 1e-9 * a * b * c, "v {} want {}", v, a * b * c);
        prop_assert!(watertight(&m).is_watertight());
        let bb = bbox(&m).unwrap();
        prop_assert!(m.positions.iter().all(|&p| bb.contains(p, 0.0)));
    }

    #[test]
    fn prism_volume_exact_and_closed(n in 3u32..200, r in 0.1..50.0f64, h in 0.1..50.0f64,
                                     x in coord(), y in coord(), z in coord()) {
        let m = prism(n, r, h, [x, y, z]);
        let want = f64::from(n) / 2.0 * (2.0 * PI / f64::from(n)).sin() * r * r * h;
        let v = signed_volume(&m);
        prop_assert!(v > 0.0);
        prop_assert!((v - want).abs() <= 1e-9 * want, "v {} want {}", v, want);
        prop_assert!(watertight(&m).is_watertight());
        let bb = bbox(&m).unwrap();
        prop_assert!(m.positions.iter().all(|&p| bb.contains(p, 0.0)));
    }

    #[test]
    fn triangle_order_and_weld_do_not_change_result(seed in any::<u64>(), n in 3u32..64) {
        let m = prism(n, 10.0, 5.0, [0.0; 3]);
        let mut shuffled = m.clone();
        // Deterministic Fisher-Yates from the seed.
        let mut s = seed | 1;
        for i in (1..shuffled.indices.len()).rev() {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            shuffled.indices.swap(i, (s % (i as u64 + 1)) as usize);
        }
        prop_assert_eq!(watertight(&shuffled), watertight(&m));
        prop_assert!((signed_volume(&shuffled) - signed_volume(&m)).abs() <= 1e-9);
        let w = weld(&shuffled, 1e-5);
        prop_assert!(watertight(&w).is_watertight());
        prop_assert_eq!(w.indices.len(), m.indices.len());
    }
}
