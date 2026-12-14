//! Kernel bake-off adapter for OCCT 8.0.2 through `cadrum` 0.9.3 (Phase 1,
//! tasks 1.8–1.9). Throwaway spike code.
//!
//! The method, the cases K1–K11 and the adapter contract are defined in
//! `docs/specs/kernel-benchmark.md` ("Method and cases (task 1.5)"). Every case
//! runs in a child copy of this binary (`run_case_isolated`) so an OCCT abort is
//! recorded as `status = panic` instead of killing the run.
//!
//! Usage:
//!   kbench-occt            run every case, write `results/occt-cadrum.jsonl`
//!   kbench-occt K3 K9a     run only these cases (printed, results file not written)
//!   kbench-occt --probe    degenerate-input crash probes (printed only, not scored)
//!
//! All lengths are millimeters.

use std::collections::HashSet;
use std::f64::consts::{PI, TAU};
use std::path::PathBuf;
use std::time::Instant;

use cadrum::{Boolean, DVec3, Edge, Face, Solid, Step, SurfaceKind, Tessellation};
use kernel_bench_common::{
    analytic, check_mesh, child_case, emit_child_row, read_jsonl, results_dir, run_case,
    run_case_isolated, time_median, tol, write_results, Mesh, Row, Status,
};

const KERNEL: &str = "occt-cadrum";
/// Runs of the modeling operation(s) per case for `op_ms_median`.
const OP_RUNS: usize = 5;
/// Geometric selection tolerance (mm) for picking edges and faces by position.
/// Far above OCCT's 1e-7 confusion, far below any feature size in the cases.
const SEL_TOL: f64 = 1e-6;

/// Cases built directly (K10 reruns each of these twice).
const BUILD_CASES: [&str; 11] = [
    "K1", "K2", "K3", "K4", "K5", "K6a", "K6b", "K7", "K8a", "K8b", "K11a",
];
const K10_CASES: [&str; 10] = [
    "K1", "K2", "K3", "K4", "K5", "K6a", "K6b", "K7", "K8a", "K8b",
];

fn main() {
    // Adapter contract: child-case hook first.
    if let Some(case) = child_case() {
        if let Some(probe) = case.strip_prefix("PROBE:") {
            run_probe(probe);
            return;
        }
        emit_child_row(&run_case(KERNEL, &case, || run_one(&case)));
        return;
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--probe") {
        probes();
        return;
    }

    let all = all_cases();
    let selected: Vec<String> = if args.is_empty() {
        all.clone()
    } else {
        args.clone()
    };

    let t0 = Instant::now();
    let mut rows = Vec::new();
    for case in &selected {
        let row = run_case_isolated(KERNEL, case);
        println!(
            "{:<9} {:<6} faces={:<4} vol={:<16} rel_err={:<10} op_ms={:<9} tess_ms={:<9} {}",
            row.case,
            format!("{:?}", row.status).to_lowercase(),
            row.faces.map_or("-".into(), |f| f.to_string()),
            row.volume.map_or("-".into(), |v| format!("{v:.6}")),
            row.rel_err.map_or("-".into(), |e| format!("{e:.2e}")),
            row.op_ms_median.map_or("-".into(), |v| format!("{v:.2}")),
            row.tess_ms.map_or("-".into(), |v| format!("{v:.2}")),
            row.reason.clone().unwrap_or_default()
        );
        rows.push(row);
    }
    println!("total wall time {:.1} s", t0.elapsed().as_secs_f64());

    if args.is_empty() {
        match write_results(KERNEL, &rows) {
            Ok(p) => println!("wrote {}", p.display()),
            Err(e) => eprintln!("write_results failed: {e}"),
        }
    }
}

/// Every case id in spec order.
fn all_cases() -> Vec<String> {
    let mut v: Vec<String> = [
        "K1", "K2", "K3", "K4", "K5", "K6a", "K6b", "K7", "K8a", "K8b", "K9a", "K9b", "K9c", "K9d",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.extend(K10_CASES.iter().map(|c| format!("K10:{c}")));
    v.extend(["K11a", "K11b", "K11c"].iter().map(|s| s.to_string()));
    v
}

/// Dispatch one case (runs inside the child process).
fn run_one(case: &str) -> Row {
    match case {
        "K9a" => step_round_trip(case, "K1"),
        "K9b" => step_round_trip(case, "K3"),
        "K9c" => step_cross_import(case, "K1"),
        "K9d" => step_cross_import(case, "K3"),
        c if c.starts_with("K10:") => determinism(c),
        c if BUILD_CASES.contains(&c) || c == "K11b" || c == "K11c" => measure(case, case),
        other => Row::error(KERNEL, other, format!("unknown case id {other:?}")),
    }
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

/// A built solid plus adapter notes about how it was built.
struct Built {
    solid: Solid,
    notes: Vec<String>,
}

impl Built {
    fn plain(solid: Solid) -> Built {
        Built {
            solid,
            notes: Vec::new(),
        }
    }
}

fn base_box() -> Solid {
    Solid::cube(
        DVec3::ZERO,
        DVec3::new(analytic::A, analytic::B, analytic::C),
    )
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= SEL_TOL
}

/// Build the solid for a case with cadrum's normal modeling ops.
fn build(case: &str) -> Result<Built, String> {
    let (a, b, c) = (analytic::A, analytic::B, analytic::C);
    match case {
        // K1: box, fillet all 12 edges r=3 (BRepFilletAPI_MakeFillet).
        "K1" => {
            let bx = base_box();
            let s = bx
                .fillet_edges(3.0, bx.iter_edge())
                .map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        // K2: box minus cylinder R=5 along z through (20,15), z from -1 to 21.
        "K2" => k2().map(Built::plain),
        // K3: K2, then fillet the circular hole/top edge at r=1.
        "K3" => {
            let k2 = k2()?;
            let edges: Vec<&Edge> = k2
                .iter_edge()
                .filter(|e| {
                    let (p, q) = (e.start_point(), e.end_point());
                    p.distance(q) <= SEL_TOL
                        && near(p.z, c)
                        && near(DVec3::new(p.x - 20.0, p.y - 15.0, 0.0).length(), 5.0)
                })
                .collect();
            if edges.len() != 1 {
                return Err(format!(
                    "K3 edge selection: expected 1 closed circular edge on z=20, found {}",
                    edges.len()
                ));
            }
            let s = k2.fillet_edges(1.0, edges).map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        // K4: box, remove top face, shell inward t=2 (BRepOffsetAPI_MakeThickSolid).
        "K4" => {
            let bx = base_box();
            let top: Vec<&Face> = bx
                .iter_face()
                .filter(|f| {
                    near(f.center().z, c)
                        && matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Plane))
                })
                .collect();
            if top.len() != 1 {
                return Err(format!("K4 top-face selection found {} faces", top.len()));
            }
            // Negative thickness = wall grows inward (cadrum convention).
            let s = bx.shell(-2.0, top).map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        // K5: chamfer the 4 edges parallel to z, d=2 (BRepFilletAPI_MakeChamfer).
        "K5" => {
            let bx = base_box();
            let edges: Vec<&Edge> = bx
                .iter_edge()
                .filter(|e| {
                    let (p, q) = (e.start_point(), e.end_point());
                    near(p.x, q.x) && near(p.y, q.y) && !near(p.z, q.z)
                })
                .collect();
            if edges.len() != 4 {
                return Err(format!("K5 selected {} vertical edges", edges.len()));
            }
            let s = bx.chamfer_edges(2.0, edges).map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        // K6a/b: rectangle x in [5,10], z in [0,20] in the xz-plane, revolved about z
        // (BRepPrimAPI_MakeRevol). Positive angle about +z turns +x toward +y.
        "K6a" => revolve_rect(TAU).map(Built::plain),
        "K6b" => revolve_rect(PI / 2.0).map(Built::plain),
        // K7: box minus 5 through-holes R=2 at analytic::K7_HOLE_CENTERS.
        "K7" => {
            let bx = base_box();
            let cyls: Vec<Solid> = analytic::K7_HOLE_CENTERS
                .iter()
                .map(|[x, y]| {
                    Solid::cylinder(2.0, DVec3::Z * (c + 2.0)).translate(DVec3::new(*x, *y, -1.0))
                })
                .collect();
            let mut expr = Boolean::from(&bx);
            for cy in &cyls {
                expr = expr - cy;
            }
            let s = expr.build().map_err(|e| e.to_string())?;
            Ok(Built {
                solid: s,
                notes: vec![
                    "no native pattern op in cadrum (OCCT has none at the B-rep level either; \
                     patterns are an app-level feature): one n-ary boolean \
                     box − c1 − … − c5 evaluated in a single BOPAlgo_CellsBuilder pass"
                        .into(),
                ],
            })
        }
        // K8a: L-bracket extruded 20 along y, four fillets.
        "K8a" => k8a(),
        // K8b: fillet only the 3 edges meeting at (0,0,0), r=3.
        "K8b" => {
            let bx = base_box();
            let edges: Vec<&Edge> = bx
                .iter_edge()
                .filter(|e| {
                    e.start_point().length() <= SEL_TOL || e.end_point().length() <= SEL_TOL
                })
                .collect();
            if edges.len() != 3 {
                return Err(format!("K8b selected {} corner edges", edges.len()));
            }
            let s = bx.fillet_edges(3.0, edges).map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        // K11a: impossible fillet r=15 on all edges.
        "K11a" => {
            let bx = base_box();
            let s = bx
                .fillet_edges(15.0, bx.iter_edge())
                .map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        // K11b: coplanar union with [20,60]x[0,30]x[0,20].
        "K11b" => {
            let bx = base_box();
            let other = Solid::cube(DVec3::new(20.0, 0.0, 0.0), DVec3::new(60.0, b, c));
            let s = (&bx + &other).build().map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        // K11c: coplanar difference with [10,30]x[10,30]x[10,20].
        "K11c" => {
            let bx = base_box();
            let notch = Solid::cube(DVec3::new(10.0, 10.0, 10.0), DVec3::new(30.0, 30.0, 20.0));
            let s = (&bx - &notch).build().map_err(|e| e.to_string())?;
            Ok(Built::plain(s))
        }
        other => {
            let _ = a;
            Err(format!("no construction for {other}"))
        }
    }
}

fn k2() -> Result<Solid, String> {
    let bx = base_box();
    let cyl = Solid::cylinder(5.0, DVec3::Z * (analytic::C + 2.0))
        .translate(DVec3::new(20.0, 15.0, -1.0));
    (&bx - &cyl).build().map_err(|e| e.to_string())
}

fn revolve_rect(angle: f64) -> Result<Solid, String> {
    let profile = Edge::polygon(&[
        DVec3::new(5.0, 0.0, 0.0),
        DVec3::new(10.0, 0.0, 0.0),
        DVec3::new(10.0, 0.0, 20.0),
        DVec3::new(5.0, 0.0, 20.0),
    ])
    .map_err(|e| e.to_string())?;
    Solid::revolve(&profile, DVec3::ZERO, DVec3::Z, angle).map_err(|e| e.to_string())
}

/// K8a: L profile in the xz-plane, extruded 20 along +y, then fillets:
/// heel (x=0,z=0) r=8, inner (x=5,z=5) r=3, free-end edges (x=40, z=0 and z=5) r=2.
/// cadrum's `fillet_edges` takes one radius per call, so this is three calls
/// (OCCT's BRepFilletAPI_MakeFillet could do all four edges with per-edge radii
/// in one builder).
fn k8a() -> Result<Built, String> {
    let l = analytic::LBracket::SPEC;
    let pts = [
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(l.leg_x, 0.0, 0.0),
        DVec3::new(l.leg_x, 0.0, l.t),
        DVec3::new(l.t, 0.0, l.t),
        DVec3::new(l.t, 0.0, l.leg_z),
        DVec3::new(0.0, 0.0, l.leg_z),
    ];
    let profile = Edge::polygon(&pts).map_err(|e| e.to_string())?;
    let s0 = Solid::extrude(&profile, DVec3::Y * l.w).map_err(|e| e.to_string())?;

    // Edges parallel to y at (x, z).
    let y_edge_at = |s: &Solid, x: f64, z: f64| -> Vec<usize> {
        s.iter_edge()
            .enumerate()
            .filter(|(_, e)| {
                let (p, q) = (e.start_point(), e.end_point());
                near(p.x, x) && near(q.x, x) && near(p.z, z) && near(q.z, z) && !near(p.y, q.y)
            })
            .map(|(i, _)| i)
            .collect()
    };
    let pick = |s: &Solid, idx: &[usize]| -> Vec<Edge> {
        // Shallow handles keep the edge identity (same TShape) as in `s`.
        s.iter_edge()
            .enumerate()
            .filter(|(i, _)| idx.contains(i))
            .map(|(_, e)| e.shallow())
            .collect()
    };

    let heel = y_edge_at(&s0, 0.0, 0.0);
    if heel.len() != 1 {
        return Err(format!("K8a heel selection found {}", heel.len()));
    }
    let s1 = s0
        .fillet_edges(l.r_heel, &pick(&s0, &heel))
        .map_err(|e| format!("heel r=8: {e}"))?;

    let inner = y_edge_at(&s1, l.t, l.t);
    if inner.len() != 1 {
        return Err(format!("K8a inner selection found {}", inner.len()));
    }
    let s2 = s1
        .fillet_edges(l.r_inner, &pick(&s1, &inner))
        .map_err(|e| format!("inner r=3: {e}"))?;

    let mut ends = y_edge_at(&s2, l.leg_x, 0.0);
    ends.extend(y_edge_at(&s2, l.leg_x, l.t));
    if ends.len() != 2 {
        return Err(format!("K8a end-edge selection found {}", ends.len()));
    }
    let s3 = s2
        .fillet_edges(l.r_end, &pick(&s2, &ends))
        .map_err(|e| format!("ends r=2: {e}"))?;
    Ok(Built {
        solid: s3,
        notes: vec![
            "three fillet_edges calls (r=8 heel, r=3 inner, r=2 both end edges): cadrum takes one \
             radius per call; OCCT's MakeFillet supports per-edge radii in one builder"
                .into(),
        ],
    })
}

// ---------------------------------------------------------------------------
// Measurement
// ---------------------------------------------------------------------------

fn tessellation() -> Tessellation {
    Tessellation {
        deflection_linear: tol::CHORDAL_TOL_MM,
        deflection_angular: tol::ANGULAR_TOL_RAD,
        relative_linear: false,
    }
}

/// cadrum mesh → harness mesh. cadrum emits one vertex set per B-rep face and
/// already flips the winding of REVERSED faces, so triangles face outward.
fn to_harness_mesh(m: &cadrum::Mesh) -> Result<Mesh, String> {
    let (tris, rest) = m.indices.as_chunks::<3>();
    if !rest.is_empty() {
        return Err(format!(
            "index count {} not a multiple of 3",
            m.indices.len()
        ));
    }
    let positions = m.vertices.iter().map(|v| [v.x, v.y, v.z]).collect();
    let mut indices = Vec::with_capacity(tris.len());
    for t in tris {
        let conv = |i: usize| u32::try_from(i).map_err(|_| format!("vertex index {i} > u32"));
        indices.push([conv(t[0])?, conv(t[1])?, conv(t[2])?]);
    }
    Ok(Mesh { positions, indices })
}

/// Tessellate `solid` once at 0.01 mm and fill a row from it.
fn row_from_solid(case: &str, solid: &Solid, op_ms: Option<f64>) -> Row {
    let t0 = Instant::now();
    let mesh = Solid::mesh([solid], tessellation());
    let tess_ms = t0.elapsed().as_secs_f64() * 1e3;
    let mut row = match mesh
        .map_err(|e| e.to_string())
        .and_then(|m| to_harness_mesh(&m))
    {
        Ok(m) => Row::from_mesh(KERNEL, case, &check_mesh(&m)),
        Err(e) => Row::error(KERNEL, case, format!("tessellation: {e}")),
    };
    row.tess_ms = Some(tess_ms);
    row.op_ms_median = op_ms;
    row.brep_volume = Some(solid.volume());
    row.faces = u32::try_from(solid.iter_face().count()).ok();
    row.edges = u32::try_from(solid.iter_edge().count()).ok();
    row
}

/// Build `build_id` 5 times (timed), tessellate the last result, and judge it as `case`.
fn measure(case: &str, build_id: &str) -> Row {
    let (op_ms, res) = time_median(OP_RUNS, || build(build_id));
    let built = match res {
        Ok(b) => b,
        Err(e) => {
            let mut row = Row::error(KERNEL, case, e);
            row.op_ms_median = Some(op_ms);
            if build_id == "K11a" {
                row.note("desired outcome: typed Err(Fillet) from cadrum, process kept running");
            }
            return row;
        }
    };
    let mut row = row_from_solid(case, &built.solid, Some(op_ms));
    for n in built.notes {
        row.note(n);
    }
    case_checks(build_id, &built.solid, &mut row);
    row
}

/// Per-case checks beyond `Row::from_mesh` and per-case notes.
fn case_checks(build_id: &str, solid: &Solid, row: &mut Row) {
    let (faces, expected) = (row.faces, row.expected_faces);
    match build_id {
        "K8a" | "K8b" => {
            if faces != expected {
                row.fail(format!("faces {faces:?} != expected {expected:?}"));
            }
            if build_id == "K8a" {
                if let Some(v) = row.volume {
                    if !(5_060.0 < v && v < 6_680.0) {
                        row.fail(format!("volume {v} outside bounds (5060, 6680)"));
                    }
                }
            } else if let Some(v) = row.volume {
                let (lo, hi) = (analytic::k1(), analytic::A * analytic::B * analytic::C);
                if !(lo < v && v < hi) {
                    row.fail(format!("volume {v} outside bounds ({lo}, {hi})"));
                }
            }
        }
        "K11a" => {
            row.fail("impossible fillet (r=15 > c/2) returned a solid");
        }
        "K11b" | "K11c" => {
            if faces != expected {
                let after_clean = solid
                    .clean()
                    .map(|s| s.iter_face().count().to_string())
                    .unwrap_or_else(|e| format!("clean failed: {e}"));
                row.note(format!(
                    "boolean leaves {faces:?} faces (nominal {expected:?}, coplanar faces not merged); \
                     Solid::clean (ShapeUpgrade_UnifySameDomain) gives {after_clean}"
                ));
            } else {
                row.note("coplanar faces merged by the boolean itself");
            }
        }
        _ => {
            if faces.is_some() && faces != expected {
                row.note(format!(
                    "face count {faces:?} differs from nominal {expected:?}"
                ));
            }
        }
    }
    if build_id == "K1" {
        row.note(provenance_note_fillet());
        row.note(kernel_note());
    }
    if build_id == "K3" {
        row.note(provenance_note_boolean_fillet());
    }
}

// ---------------------------------------------------------------------------
// K9: STEP
// ---------------------------------------------------------------------------

fn step_dir() -> PathBuf {
    results_dir().join("step")
}

fn step_path(kernel: &str, src_case: &str) -> PathBuf {
    step_dir().join(format!("{kernel}-{src_case}.step"))
}

fn read_step_file(path: &PathBuf) -> Result<Solid, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut solids = Solid::read_step(&mut f, Step::default()).map_err(|e| e.to_string())?;
    match solids.len() {
        1 => solids.pop().ok_or_else(|| "empty".to_string()),
        n => Err(format!("STEP import produced {n} solids, expected 1")),
    }
}

/// K9a/b: build the source case, export STEP, reimport, check.
fn step_round_trip(case: &str, src: &str) -> Row {
    let built = match build(src) {
        Ok(b) => b,
        Err(e) => return Row::error(KERNEL, case, format!("source case {src} failed: {e}")),
    };
    let src_faces = built.solid.iter_face().count();
    let path = step_path(KERNEL, src);
    let write = (|| -> Result<u64, String> {
        std::fs::create_dir_all(step_dir()).map_err(|e| e.to_string())?;
        let mut f = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        Solid::write_step([&built.solid], &mut f, Step::default()).map_err(|e| e.to_string())?;
        drop(f);
        std::fs::metadata(&path)
            .map(|m| m.len())
            .map_err(|e| e.to_string())
    })();
    let bytes = match write {
        Ok(b) => b,
        Err(e) => return Row::error(KERNEL, case, format!("STEP export: {e}")),
    };
    let (op_ms, res) = time_median(OP_RUNS, || read_step_file(&path));
    let solid = match res {
        Ok(s) => s,
        Err(e) => {
            let mut r = Row::error(KERNEL, case, format!("STEP import: {e}"));
            r.op_ms_median = Some(op_ms);
            return r;
        }
    };
    let mut row = row_from_solid(case, &solid, Some(op_ms));
    row.note(format!(
        "exported {} ({bytes} bytes, AP214 via STEPControl_Writer); op_ms = STEP import only",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    if row.faces != u32::try_from(src_faces).ok() {
        row.fail(format!(
            "face count changed in round trip: {:?} != source {src_faces}",
            row.faces
        ));
    }
    if let Some(bv) = row.brep_volume {
        let sv = built.solid.volume();
        row.note(format!(
            "brep_volume rel diff vs source solid {:.2e}",
            tol::rel_err(bv, sv)
        ));
    }
    row
}

/// K9c/d: import the other kernel's STEP export of K1/K3.
fn step_cross_import(case: &str, src: &str) -> Row {
    // Other kernels in the bake-off, in preference order.
    let candidates = ["truck", "monstertruck"];
    let found = candidates
        .iter()
        .map(|k| (*k, step_path(k, src)))
        .find(|(_, p)| p.is_file());
    let Some((other, path)) = found else {
        let mut r = Row::error(
            KERNEL,
            case,
            format!(
                "cross-import pending: no {} in results/step/",
                candidates
                    .iter()
                    .map(|k| format!("{k}-{src}.step"))
                    .collect::<Vec<_>>()
                    .join(" or ")
            ),
        );
        r.note("not a kernel failure: the other adapter has not exported its STEP file yet");
        return r;
    };
    let (op_ms, res) = time_median(OP_RUNS, || read_step_file(&path));
    let solid = match res {
        Ok(s) => s,
        Err(e) => {
            let mut r = Row::error(
                KERNEL,
                case,
                format!("STEP import of {}: {e}", path.display()),
            );
            r.op_ms_median = Some(op_ms);
            r.note(format!("source kernel: {other}"));
            return r;
        }
    };
    let mut row = row_from_solid(case, &solid, Some(op_ms));
    row.note(format!("source kernel: {other} ({})", path.display()));
    // Face count must match the source kernel's own count for the source case
    // when its results file reports it; otherwise compare with the nominal count.
    let src_faces = read_jsonl(&results_dir().join(format!("{other}.jsonl")))
        .ok()
        .and_then(|rows| {
            rows.into_iter()
                .find(|r| r.case == src)
                .and_then(|r| r.faces)
        });
    match src_faces {
        Some(f) => {
            if row.faces != Some(f) {
                row.fail(format!(
                    "face count {:?} != {other}'s own {src} count {f}",
                    row.faces
                ));
            }
        }
        None => {
            row.note(format!(
                "{other}.jsonl has no {src} face count; compared with nominal"
            ));
            if row.faces != row.expected_faces {
                row.fail(format!(
                    "face count {:?} != nominal {:?}",
                    row.faces, row.expected_faces
                ));
            }
        }
    }
    row
}

// ---------------------------------------------------------------------------
// K10: determinism
// ---------------------------------------------------------------------------

fn determinism(case: &str) -> Row {
    let src = kernel_bench_common::case_base(case);
    let r1 = measure(src, src);
    let r2 = measure(src, src);
    let mut row = r1.clone();
    row.case = case.to_owned();
    row.notes
        .retain(|n| !n.starts_with("provenance") && !n.starts_with("kernel:"));
    let mut why = Vec::new();
    if r1.status != Status::Pass || r2.status != Status::Pass {
        why.push(format!(
            "runs not both pass: {:?} / {:?}",
            r1.status, r2.status
        ));
    }
    let cmp = |name: &str, a: Option<f64>, b: Option<f64>, why: &mut Vec<String>| match (a, b) {
        (Some(a), Some(b)) if tol::deterministic(a, b) => {}
        (a, b) => why.push(format!("{name} differs: {a:?} vs {b:?}")),
    };
    cmp("volume", r1.volume, r2.volume, &mut why);
    cmp("brep_volume", r1.brep_volume, r2.brep_volume, &mut why);
    if r1.faces != r2.faces || r1.edges != r2.edges {
        why.push(format!(
            "topology differs: faces {:?}/{:?}, edges {:?}/{:?}",
            r1.faces, r2.faces, r1.edges, r2.edges
        ));
    }
    if r1.triangles != r2.triangles {
        row.note(format!(
            "triangle counts differ: {:?} vs {:?}",
            r1.triangles, r2.triangles
        ));
    }
    let dv = match (r1.volume, r2.volume) {
        (Some(a), Some(b)) => tol::rel_err(a, b),
        _ => f64::NAN,
    };
    let db = match (r1.brep_volume, r2.brep_volume) {
        (Some(a), Some(b)) => tol::rel_err(a, b),
        _ => f64::NAN,
    };
    row.note(format!(
        "two runs in one process: volume rel diff {dv:.1e}, brep_volume rel diff {db:.1e}"
    ));
    if why.is_empty() {
        row.status = Status::Pass;
        row.reason = None;
    } else {
        row.status = Status::Fail;
        row.reason = Some(why.join("; "));
    }
    row
}

// ---------------------------------------------------------------------------
// Provenance (task 1.9)
// ---------------------------------------------------------------------------

/// Face history after a fillet: what `Solid::iter_history` exposes.
fn history_summary(before: &Solid, after: &Solid) -> String {
    let src_faces: HashSet<u64> = before.iter_face().map(|f| f.id()).collect();
    let post_faces: HashSet<u64> = after.iter_face().map(|f| f.id()).collect();
    let hist: Vec<[u64; 2]> = after.iter_history().collect();
    let identity = hist.iter().filter(|[p, s]| p == s).count();
    let modified = hist.iter().filter(|[p, s]| p != s).count();
    let covered_post: HashSet<u64> = hist.iter().map(|[p, _]| *p).collect();
    let covered_src: HashSet<u64> = hist.iter().map(|[_, s]| *s).collect();
    let uncovered_post = post_faces.difference(&covered_post).count();
    let deleted_src = src_faces.difference(&covered_src).count();
    let foreign = hist
        .iter()
        .filter(|[p, s]| !post_faces.contains(p) || !src_faces.contains(s))
        .count();
    format!(
        "{} pairs ({identity} unchanged, {modified} modified); {uncovered_post}/{} result faces \
         without a source (generated from edges: not reported); {deleted_src} source faces \
         without an image (deleted, implicit); {foreign} pairs referencing foreign ids",
        hist.len(),
        post_faces.len()
    )
}

fn provenance_note_fillet() -> String {
    let bx = base_box();
    let summary = match bx.fillet_edges(3.0, bx.iter_edge()) {
        Ok(s) => history_summary(&bx, &s),
        Err(e) => format!("fillet failed: {e}"),
    };
    format!(
        "provenance: face-level Modified history only, via Solid::iter_history() -> [post_id, src_id] \
         (TShape-pointer ids; cadrum ffi.cpp relay_from_builder over BRepFilletAPI_MakeFillet::Modified). \
         K1 fillet: {summary}. No Generated (edge->fillet face), no edge/vertex history, no explicit \
         IsDeleted; ids are process-local pointers (not persistent)."
    )
}

fn provenance_note_boolean_fillet() -> String {
    let summary = (|| -> Result<String, String> {
        // Build the K2 operands here so their face ids are the history's src ids.
        let bx = base_box();
        let cyl = Solid::cylinder(5.0, DVec3::Z * (analytic::C + 2.0))
            .translate(DVec3::new(20.0, 15.0, -1.0));
        let k2 = (&bx - &cyl).build().map_err(|e| e.to_string())?;
        let box_ids: HashSet<u64> = bx.iter_face().map(|f| f.id()).collect();
        let cyl_ids: HashSet<u64> = cyl.iter_face().map(|f| f.id()).collect();
        let post_ids: HashSet<u64> = k2.iter_face().map(|f| f.id()).collect();
        let hist: Vec<[u64; 2]> = k2.iter_history().collect();
        let from_box = hist.iter().filter(|[_, s]| box_ids.contains(s)).count();
        let from_cyl = hist.iter().filter(|[_, s]| cyl_ids.contains(s)).count();
        let covered: HashSet<u64> = hist.iter().map(|[p, _]| *p).collect();
        let foreign = hist
            .iter()
            .filter(|[p, s]| !post_ids.contains(p) || !(box_ids.contains(s) || cyl_ids.contains(s)))
            .count();
        let hb = format!(
            "{} pairs ({from_box} from box faces, {from_cyl} from cylinder faces), {}/{} result \
             faces covered, {foreign} pairs with foreign ids",
            hist.len(),
            covered.intersection(&post_ids).count(),
            post_ids.len()
        );
        // Then the K3 fillet on that same K2.
        let edges: Vec<&Edge> = k2
            .iter_edge()
            .filter(|e| {
                let (p, q) = (e.start_point(), e.end_point());
                p.distance(q) <= SEL_TOL && near(p.z, analytic::C)
            })
            .collect();
        let k3 = k2.fillet_edges(1.0, edges).map_err(|e| e.to_string())?;
        let hf = history_summary(&k2, &k3);
        Ok(format!(
            "box − cylinder (K2) boolean: {hb}. K2 -> K3 fillet: {hf}"
        ))
    })();
    format!(
        "provenance: {}",
        summary.unwrap_or_else(|e| format!("failed: {e}"))
    )
}

fn kernel_note() -> String {
    "kernel: OCCT 8.0.2 (prebuilt static, occt-8_0_2_rev0) via cadrum 0.9.3 (MIT wrapper, cxx bridge); \
     every case run in a child process (run_case_isolated); tessellation BRepMesh_IncrementalMesh \
     linear 0.01 mm absolute, angular 0.1 rad; CPU shared with other agents during timing"
        .into()
}

// ---------------------------------------------------------------------------
// Degenerate-input probes (not scored; for the qualitative error-handling note)
// ---------------------------------------------------------------------------

const PROBES: [&str; 8] = [
    "cube-zero",
    "cylinder-r0",
    "fillet-r0",
    "fillet-negative",
    "line-zero",
    "revolve-zero-angle",
    "boolean-disjoint",
    "step-garbage",
];

fn probes() {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("current_exe: {e}");
            return;
        }
    };
    for p in PROBES {
        let out = std::process::Command::new(&exe)
            .arg(kernel_bench_common::CHILD_FLAG)
            .arg(format!("PROBE:{p}"))
            .output();
        match out {
            Ok(o) => {
                let stdout = String::from_utf8_lossy(&o.stdout);
                let stderr = String::from_utf8_lossy(&o.stderr);
                let last = stdout.lines().last().unwrap_or("").to_owned();
                let err_tail = stderr.lines().last().unwrap_or("").to_owned();
                println!("{p:<20} exit={} | {last} | {err_tail}", o.status);
            }
            Err(e) => println!("{p:<20} spawn failed: {e}"),
        }
    }
}

fn run_probe(p: &str) {
    let res = std::panic::catch_unwind(|| -> String {
        let bx = base_box();
        match p {
            "cube-zero" => {
                let s = Solid::cube(DVec3::ZERO, DVec3::ZERO);
                format!("returned solid, volume {}", s.volume())
            }
            "cylinder-r0" => {
                let s = Solid::cylinder(0.0, DVec3::Z * 10.0);
                format!("returned solid, volume {}", s.volume())
            }
            "fillet-r0" => match bx.fillet_edges(0.0, bx.iter_edge()) {
                Ok(s) => format!("Ok, volume {}", s.volume()),
                Err(e) => format!("Err({e})"),
            },
            "fillet-negative" => match bx.fillet_edges(-1.0, bx.iter_edge()) {
                Ok(s) => format!("Ok, volume {}", s.volume()),
                Err(e) => format!("Err({e})"),
            },
            "line-zero" => match Edge::line(DVec3::ZERO, DVec3::ZERO) {
                Ok(_) => "Ok (zero-length line accepted)".into(),
                Err(e) => format!("Err({e})"),
            },
            "revolve-zero-angle" => match revolve_rect(0.0) {
                Ok(s) => format!("Ok, volume {}", s.volume()),
                Err(e) => format!("Err({e})"),
            },
            "boolean-disjoint" => {
                let far = Solid::cube(DVec3::splat(100.0), DVec3::splat(110.0));
                match (&bx * &far).build() {
                    Ok(s) => format!("Ok, volume {}", s.volume()),
                    Err(e) => format!("Err({e})"),
                }
            }
            "step-garbage" => {
                let mut bytes: &[u8] = b"ISO-10303-21;\nHEADER;\nthis is not step\n";
                match Solid::read_step(&mut bytes, Step::default()) {
                    Ok(v) => format!("Ok, {} solids", v.len()),
                    Err(e) => format!("Err({e})"),
                }
            }
            other => format!("unknown probe {other}"),
        }
    });
    match res {
        Ok(s) => println!("{s}"),
        Err(_) => println!("rust panic"),
    }
}
