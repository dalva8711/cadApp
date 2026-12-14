//! Task 1.4 OCCT smoke test: opencascade 0.3.0 (bschwind/opencascade-rs).
//!
//! Usage:
//!   occt-smoke-opencascade            -> 40x30x20 box, fillet r=3 on all edges, volume, STEP export
//!   occt-smoke-opencascade bad-sys    -> r=50 via opencascade-sys, guarded by IsDone()
//!   occt-smoke-opencascade bad-hl     -> r=50 via the high-level Shape::fillet (no Result in API)
//!
//! Throwaway spike code. Only the volume check matters for review.

use opencascade::primitives::Shape;
use opencascade_sys::{b_rep_fillet_api, b_rep_g_prop, b_rep_prim_api, g_prop, gp, message, top_abs, top_exp, topo_ds};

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

/// Box + fillet entirely through opencascade-sys, returning the volume or None if the fillet
/// is not done. Checks IsDone() before calling Shape(), which would throw StdFail_NotDone.
fn sys_fillet_volume(r: f64) -> Option<f64> {
    let origin = gp::new_point(0.0, 0.0, 0.0);
    let mut mk_box = b_rep_prim_api::BRepPrimAPI_MakeBox_new(&origin, A, B, C);
    let box_shape = mk_box.pin_mut().Shape();
    let mut fillet = b_rep_fillet_api::BRepFilletAPI_MakeFillet_new(box_shape);
    let mut explorer = top_exp::TopExp_Explorer_new(box_shape, top_abs::TopAbs_ShapeEnum::TopAbs_EDGE);
    let mut n = 0;
    while explorer.More() {
        let edge = topo_ds::TopoDS::Edge(explorer.Current());
        fillet.pin_mut().add_edge(r, edge);
        n += 1;
        explorer.pin_mut().Next();
    }
    eprintln!("sys: added {n} edge visits (12 unique edges, each seen twice by TopExp_Explorer)");
    let progress = message::Message_ProgressRange_new();
    fillet.pin_mut().Build(&progress);
    if !fillet.IsDone() {
        return None;
    }
    let shape = fillet.pin_mut().Shape();
    let mut props = g_prop::GProps_new();
    b_rep_g_prop::BRepGProp::VolumeProperties(shape, props.pin_mut(), true, false, false);
    Some(props.Mass())
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    match mode.as_str() {
        "bad-sys" => {
            println!("bad-sys: fillet r=50 via opencascade-sys with IsDone() guard ...");
            match sys_fillet_volume(50.0) {
                Some(v) => println!("bad-sys: UNEXPECTED success, volume = {v}"),
                None => println!("bad-sys: IsDone() == false -> handled as an error, process survives"),
            }
        }
        "bad-hl" => {
            println!("bad-hl: fillet r=50 via high-level Shape::fillet (returns Shape, not Result) ...");
            let shape = Shape::box_with_dimensions(A, B, C).fillet(50.0);
            println!("bad-hl: returned without aborting; shape_type = {:?}", shape.shape_type());
        }
        _ => {
            let expected = analytic_volume(A, B, C, R);
            // High-level API: box + fillet all edges + STEP export.
            let t = std::time::Instant::now();
            let shape = Shape::box_with_dimensions(A, B, C).fillet(R);
            let hl_ms = t.elapsed().as_secs_f64() * 1e3;
            let step = std::env::temp_dir().join("occt-smoke-opencascade.step");
            match shape.write_step(&step) {
                Ok(()) => println!("STEP written: {} ({} bytes)", step.display(), std::fs::metadata(&step).map(|m| m.len()).unwrap_or(0)),
                Err(e) => println!("STEP export failed: {e:?}"),
            }
            println!("high-level fillet took {hl_ms:.2} ms");
            // Volume: the high-level crate has no volume API and keeps `inner` pub(crate),
            // so the same operation is repeated through opencascade-sys.
            match sys_fillet_volume(R) {
                Some(v) => {
                    let rel = (v - expected).abs() / expected;
                    println!("volume      = {v:.6} mm^3");
                    println!("analytic    = {expected:.6} mm^3");
                    println!("rel. error  = {rel:.3e} -> {}", if rel < REL_TOL { "PASS" } else { "FAIL" });
                }
                None => println!("sys fillet not done (unexpected)"),
            }
        }
    }
}
