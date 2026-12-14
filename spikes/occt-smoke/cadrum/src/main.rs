//! Task 1.4 OCCT smoke test: cadrum 0.9.3 (MIT wrapper, prebuilt static OCCT 8.0.2).
//!
//! Usage:
//!   occt-smoke-cadrum        -> 40x30x20 box, fillet r=3 on all edges, volume, STEP export
//!   occt-smoke-cadrum bad    -> fillet r=50 on all edges: expect Err, not an abort
//!
//! Throwaway spike code. Only the volume check matters for review.

use cadrum::{DVec3, Solid};

const A: f64 = 40.0;
const B: f64 = 30.0;
const C: f64 = 20.0;
const R: f64 = 3.0;
const REL_TOL: f64 = 1e-3;

/// Analytic volume of an a x b x c box with all 12 edges filleted at radius r.
fn analytic_volume(a: f64, b: f64, c: f64, r: f64) -> f64 {
    let (ai, bi, ci) = (a - 2.0 * r, b - 2.0 * r, c - 2.0 * r);
    let pi = std::f64::consts::PI;
    ai * bi * ci + 2.0 * r * (ai * bi + bi * ci + ai * ci) + pi * r * r * (ai + bi + ci) + 4.0 / 3.0 * pi * r * r * r
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let cube = Solid::cube(DVec3::ZERO, DVec3::new(A, B, C));
    println!("box: {} unique edges, volume {:.6} (expect {})", cube.iter_edge().count(), cube.volume(), A * B * C);

    if mode == "bad" {
        println!("bad: fillet r=50 on all edges ...");
        match cube.fillet_edges(50.0, cube.iter_edge()) {
            Ok(s) => println!("bad: UNEXPECTED Ok, volume = {}", s.volume()),
            Err(e) => println!("bad: Err({e:?}) -> handled as a typed error, process survives"),
        }
        return;
    }

    let expected = analytic_volume(A, B, C, R);
    let t = std::time::Instant::now();
    let filleted = match cube.fillet_edges(R, cube.iter_edge()) {
        Ok(s) => s,
        Err(e) => {
            println!("fillet failed: {e:?}");
            std::process::exit(1);
        }
    };
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let v = filleted.volume();
    let rel = (v - expected).abs() / expected;
    println!("fillet took {ms:.2} ms");
    println!("volume      = {v:.6} mm^3");
    println!("analytic    = {expected:.6} mm^3");
    println!("rel. error  = {rel:.3e} -> {}", if rel < REL_TOL { "PASS" } else { "FAIL" });

    let step = std::env::temp_dir().join("occt-smoke-cadrum.step");
    let res = std::fs::File::create(&step)
        .map_err(cadrum::Error::Io)
        .and_then(|mut f| Solid::write_step([&filleted], &mut f, Default::default()));
    match res {
        Ok(()) => println!("STEP written: {} ({} bytes)", step.display(), std::fs::metadata(&step).map(|m| m.len()).unwrap_or(0)),
        Err(e) => println!("STEP export failed: {e:?}"),
    }
}
