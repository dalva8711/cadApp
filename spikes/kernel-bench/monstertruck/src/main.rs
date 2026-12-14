//! monstertruck 0.4.3 adapter for the Phase 1 kernel bake-off (task 1.7).
//!
//! Throwaway spike code. Runs only the cases the truck adapter fails (plus
//! K11, which is a hard gate). Method and cases: `docs/specs/kernel-benchmark.md`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use kernel_bench_common::analytic::{A, B, C, K7_HOLE_CENTERS};
use kernel_bench_common::tol::{deterministic, CHORDAL_TOL_MM};
use kernel_bench_common::{
    check_mesh, child_case, emit_child_row, read_jsonl, results_dir, run_case, run_case_isolated,
    time_median, write_results, Mesh, Row, Status,
};
use monstertruck::meshing::prelude::{MeshableShape, MeshedShape, RobustMeshableShape};
use monstertruck::modeling::builder::SweepAngle;
use monstertruck::modeling::{
    builder, fillet_edges, primitive, BoundingBox, Edge, FilletOptions, FilletProfile, Point3,
    Shell, Solid, Vector3,
};

const KERNEL: &str = "monstertruck";
/// Tolerance handed to `monstertruck_solid::{difference, or}`, mm.
const BOOL_TOL: f64 = 0.01;
/// Geometric tolerance for picking edges by position, mm.
const PICK_TOL: f64 = 1e-6;
/// `revolve` division for full revolutions.
const FULL_REV_DIVISION: usize = 2;

const KERNEL_NOTES: &[&str] = &[
    "monstertruck 0.4.3 (crates.io, Apache-2.0; fork of truck by virtualritz) with features modeling, meshing, solid, step",
    "run only on the cases truck fails (K1, K3, K4, K5, K7, K8b, K9, their K10 rows) plus K11 (hard gate)",
    "provenance: none found (no generated/modified/deleted history in monstertruck-topology/-solid/-fillet; IDs are Arc pointer addresses, as in truck)",
    "no B-rep mass properties: brep_volume is null",
    "CPU contended by other agents during the run: timings are indicative only",
    "clean release build (local, deps downloaded, load ~20 on 10 cores): 25.8 s wall, 152 CPU-s; pure Rust, no toolchain beyond cargo",
    "stripped release binary 4,875,584 B = +4.5 MB vs spikes/hello (342,920 B); harness-only probe is 445,848 B, so the kernel adds ~+4.4 MB",
];

fn main() {
    if let Some(case) = child_case() {
        let row = run_case(KERNEL, &case, || run_one(&case));
        emit_child_row(&row);
        return;
    }
    let base = ["K1", "K3", "K4", "K5", "K7", "K8b"];
    let mut cases: Vec<String> = base.iter().map(|s| s.to_string()).collect();
    cases.extend(["K9a", "K9b", "K9c", "K9d"].map(String::from));
    cases.extend(base.iter().filter(|c| **c != "K4").map(|c| format!("K10:{c}")));
    cases.extend(["K11a", "K11b", "K11c"].map(String::from));
    let filter: Vec<String> = std::env::args().skip(1).collect();
    if !filter.is_empty() {
        cases.retain(|c| filter.contains(c));
    }
    let mut rows = Vec::new();
    for c in &cases {
        let t0 = Instant::now();
        let row = run_case_isolated(KERNEL, c);
        eprintln!(
            "{:8} {:6} {:>8.1}s  {}",
            row.case,
            format!("{:?}", row.status).to_lowercase(),
            t0.elapsed().as_secs_f64(),
            row.reason.as_deref().unwrap_or("")
        );
        rows.push(row);
    }
    // Per-kernel notes go on the K1 row (spec), whatever K1's status.
    if let Some(k1) = rows.iter_mut().find(|r| r.case == "K1") {
        for n in KERNEL_NOTES {
            k1.note(*n);
        }
            }
    if filter.is_empty() {
        match write_results(KERNEL, &rows) {
            Ok(p) => eprintln!("wrote {}", p.display()),
            Err(e) => eprintln!("write_results failed: {e}"),
        }
    }
}

#[derive(Debug, Clone)]
struct Failure {
    status: Status,
    reason: String,
}
fn error(reason: impl Into<String>) -> Failure {
    Failure { status: Status::Error, reason: reason.into() }
}

type StepSolid = monstertruck::topology::Solid<
    Point3,
    monstertruck::step::load::step_geometry::Curve3D,
    monstertruck::step::load::step_geometry::Surface,
>;

enum Shape {
    M(Solid),
    I(StepSolid),
}

/// A built shape plus check failures found during construction (e.g. a
/// fillet call that returned `Ok` but silently skipped edges).
type Built = (Shape, Vec<String>);

fn counts<Cv, S>(s: &monstertruck::topology::Solid<Point3, Cv, S>) -> (u32, u32) {
    let faces = s.face_iter().count() as u32;
    let edges = s.edge_iter().map(|e| e.id()).collect::<HashSet<_>>().len() as u32;
    (faces, edges)
}

fn poly_to_mesh(poly: &monstertruck::meshing::prelude::PolygonMesh) -> Mesh {
    let positions = poly.positions().iter().map(|p| [p.x, p.y, p.z]).collect();
    let indices = poly
        .faces()
        .triangle_iter()
        .map(|t| [t[0].pos as u32, t[1].pos as u32, t[2].pos as u32])
        .collect();
    Mesh { positions, indices }
}

impl Shape {
    fn counts(&self) -> (u32, u32) {
        match self {
            Shape::M(s) => counts(s),
            Shape::I(s) => counts(s),
        }
    }
    fn mesh(&self) -> (Mesh, usize) {
        match self {
            Shape::M(s) => {
                let m = s.triangulation(CHORDAL_TOL_MM);
                let failed = m.face_iter().filter(|f| f.surface().is_none()).count();
                (poly_to_mesh(&m.to_polygon()), failed)
            }
            Shape::I(s) => {
                let m = s.robust_triangulation(CHORDAL_TOL_MM);
                let failed = m.face_iter().filter(|f| f.surface().is_none()).count();
                (poly_to_mesh(&m.to_polygon()), failed)
            }
        }
    }
}

fn p3(x: f64, y: f64, z: f64) -> Point3 { Point3::new(x, y, z) }

fn box_solid(min: [f64; 3], max: [f64; 3]) -> Solid {
    primitive::cuboid(BoundingBox::from_iter([p3(min[0], min[1], min[2]), p3(max[0], max[1], max[2])]))
}
fn base_box() -> Solid { box_solid([0.0; 3], [A, B, C]) }

fn cylinder(cx: f64, cy: f64, r: f64, z0: f64, z1: f64) -> Result<Solid, Failure> {
    let v = builder::vertex(p3(cx + r, cy, z0));
    let w = builder::revolve(&v, p3(cx, cy, z0), Vector3::unit_z(), SweepAngle::Closed, FULL_REV_DIVISION);
    let f = builder::try_attach_plane(vec![w]).map_err(|e| error(format!("try_attach_plane: {e}")))?;
    Ok(builder::extrude(&f, Vector3::new(0.0, 0.0, z1 - z0)))
}

fn difference(a: &Solid, b: &Solid) -> Result<Solid, Failure> {
    monstertruck::solid::difference(a, b, BOOL_TOL).map_err(|e| error(format!("difference: {e}")))
}

fn edge_samples(e: &Edge) -> [Point3; 3] {
    use monstertruck::modeling::{BoundedCurve, ParametricCurve};
    let c = e.curve();
    let (t0, t1) = c.range_tuple();
    [e.front().point(), e.back().point(), c.subs(0.5 * (t0 + t1))]
}

fn on_line(e: &Edge, p: [f64; 3], d: [f64; 3]) -> bool {
    use monstertruck::modeling::InnerSpace;
    let p = p3(p[0], p[1], p[2]);
    let d = Vector3::new(d[0], d[1], d[2]);
    edge_samples(e).iter().all(|q| {
        let v = *q - p;
        (v - d * v.dot(d)).magnitude() < PICK_TOL
    })
}

fn on_circle(e: &Edge, cx: f64, cy: f64, r: f64, z: f64) -> bool {
    edge_samples(e)
        .iter()
        .all(|q| (q.z - z).abs() < PICK_TOL && ((q.x - cx).hypot(q.y - cy) - r).abs() < 1e-5)
}

/// Fillet (or chamfer) the selected edges in ONE `fillet_edges` call (the
/// high-level multi-edge API), then re-validate as a solid.
fn fillet(
    solid: &Solid,
    select: impl Fn(&Edge) -> bool,
    want: usize,
    r: f64,
    profile: FilletProfile,
) -> Result<Built, Failure> {
    let mut boundaries = solid.clone().into_boundaries();
    let mut shell: Shell = match boundaries.len() {
        1 => boundaries.remove(0),
        n => return Err(error(format!("expected 1 shell, got {n}"))),
    };
    let edges: Vec<Edge> = {
        let mut seen = HashSet::new();
        shell.edge_iter().filter(|e| seen.insert(e.id()) && select(e)).collect()
    };
    if edges.len() != want {
        return Err(error(format!("selected {} edges, expected {want}", edges.len())));
    }
    let opts = FilletOptions::constant(r).with_profile(profile);
    let before = shell.len();
    fillet_edges(&mut shell, &edges, Some(&opts)).map_err(|e| error(format!("fillet_edges: {e}")))?;
    let added = shell.len().saturating_sub(before);
    let mut fails = Vec::new();
    if added < edges.len() {
        fails.push(format!(
            "fillet_edges returned Ok but added {added} blend face(s) for {} selected edge(s): edges silently skipped",
            edges.len()
        ));
    }
    Solid::try_new(vec![shell])
        .map(|s| (Shape::M(s), fails))
        .map_err(|e| error(format!("filleted shell is not a valid solid: {e}")))
}

fn k2_solid() -> Result<Solid, Failure> {
    difference(&base_box(), &cylinder(20.0, 15.0, 5.0, -1.0, 21.0)?)
}

fn is_box_edge(e: &Edge) -> bool {
    let lines = [
        ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, B, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, C], [1.0, 0.0, 0.0]),
        ([0.0, B, C], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([A, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, C], [0.0, 1.0, 0.0]),
        ([A, 0.0, C], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([A, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, B, 0.0], [0.0, 0.0, 1.0]),
        ([A, B, 0.0], [0.0, 0.0, 1.0]),
    ];
    lines.iter().any(|(p, d)| on_line(e, *p, *d))
}

fn build(case: &str) -> Result<Built, Failure> {
    match case {
        "K1" => fillet(&base_box(), is_box_edge, 12, 3.0, FilletProfile::Round),
        "K3" => {
            let k2 = k2_solid()?;
            let mut seen = HashSet::new();
            let n = k2
                .edge_iter()
                .filter(|e| seen.insert(e.id()) && on_circle(e, 20.0, 15.0, 5.0, C))
                .count();
            fillet(&k2, |e| on_circle(e, 20.0, 15.0, 5.0, C), n.max(1), 1.0, FilletProfile::Round)
        }
        "K4" => Err(error(
            "unsupported: monstertruck has no shell/hollow/offset operation",
        )),
        "K5" => fillet(
            &base_box(),
            |e| {
                [[0.0, 0.0], [A, 0.0], [0.0, B], [A, B]]
                    .iter()
                    .any(|[x, y]| on_line(e, [*x, *y, 0.0], [0.0, 0.0, 1.0]))
            },
            4,
            2.0,
            FilletProfile::Chamfer,
        ),
        "K7" => {
            let mut s = base_box();
            for (i, [x, y]) in K7_HOLE_CENTERS.into_iter().enumerate() {
                s = difference(&s, &cylinder(x, y, 2.0, -1.0, 21.0)?)
                    .map_err(|f| Failure { reason: format!("hole {} of 5: {}", i + 1, f.reason), ..f })?;
            }
            Ok((Shape::M(s), vec![]))
        }
        "K8b" => fillet(
            &base_box(),
            |e| {
                on_line(e, [0.0; 3], [1.0, 0.0, 0.0])
                    || on_line(e, [0.0; 3], [0.0, 1.0, 0.0])
                    || on_line(e, [0.0; 3], [0.0, 0.0, 1.0])
            },
            3,
            3.0,
            FilletProfile::Round,
        ),
        "K11a" => fillet(&base_box(), is_box_edge, 12, 15.0, FilletProfile::Round),
        "K11b" => monstertruck::solid::or(&base_box(), &box_solid([20.0, 0.0, 0.0], [60.0, 30.0, 20.0]), BOOL_TOL)
            .map(|s| (Shape::M(s), vec![]))
            .map_err(|e| error(format!("or: {e}"))),
        "K11c" => difference(&base_box(), &box_solid([10.0, 10.0, 10.0], [30.0, 30.0, 20.0]))
            .map(|s| (Shape::M(s), vec![])),
        _ => Err(error(format!("unknown case {case}"))),
    }
}

fn case_notes(case: &str) -> Vec<String> {
    let mut n = Vec::new();
    if matches!(case, "K3" | "K7") {
        n.push(format!(
            "hole cylinders built by closed revolve (division {FULL_REV_DIVISION}): wall split into {FULL_REV_DIVISION} faces; boolean tol {BOOL_TOL} mm"
        ));
    }
    if case == "K7" {
        n.push("no native pattern op: five sequential differences".into());
    }
    if matches!(case, "K1" | "K3" | "K8b" | "K11a") {
        n.push("one fillet_edges call (FilletOptions::constant, default divisions 5)".into());
    }
    if case == "K5" {
        n.push("native chamfer: fillet_edges with FilletProfile::Chamfer, radius = d = 2".into());
    }
    n
}

fn measure(case: &str, row_case: &str) -> (Row, Option<Shape>) {
    let (op_ms, res) = time_median(5, || build(case));
    let (shape, fails) = match res {
        Ok(s) => s,
        Err(f) => {
            let mut row = Row::outcome(KERNEL, row_case, f.status, Some(f.reason));
            row.op_ms_median = Some(op_ms);
            for n in case_notes(case) {
                row.note(n);
            }
            return (row, None);
        }
    };
    let mut row = row_from_shape(row_case, &shape, op_ms);
    for f in fails {
        row.fail(f);
    }
    for n in case_notes(case) {
        row.note(n);
    }
    if case == "K8b" {
        if let (Some(f), Some(ef)) = (row.faces, row.expected_faces) {
            if f != ef {
                row.fail(format!("face count {f} != expected {ef}"));
            }
        }
    }
    if case == "K11a" {
        row.fail("returned a solid for an impossible fillet (r = 15 > c/2)");
    }
    (row, Some(shape))
}

fn row_from_shape(row_case: &str, shape: &Shape, op_ms: f64) -> Row {
    let t0 = Instant::now();
    let (mesh, failed) = shape.mesh();
    let tess_ms = t0.elapsed().as_secs_f64() * 1e3;
    let mut row = Row::from_mesh(KERNEL, row_case, &check_mesh(&mesh));
    let (faces, edges) = shape.counts();
    row.faces = Some(faces);
    row.edges = Some(edges);
    row.op_ms_median = Some(op_ms);
    row.tess_ms = Some(tess_ms);
    if failed > 0 {
        row.fail(format!("{failed} face(s) failed to tessellate"));
    }
    row
}

// -------------------------------------------------------------------- STEP

fn step_path(name: &str) -> PathBuf { results_dir().join("step").join(name) }

fn export_step(solid: &Solid, name: &str) -> Result<PathBuf, Failure> {
    use monstertruck::step::save;
    let compressed = solid.compress();
    let s = save::CompleteStepDisplay::new(
        save::StepModel::from(&compressed),
        save::StepHeaderDescriptor {
            organization_system: "cadApp kernel-bench (monstertruck)".to_owned(),
            ..Default::default()
        },
    )
    .to_string();
    let path = step_path(name);
    std::fs::create_dir_all(results_dir().join("step"))
        .and_then(|_| std::fs::write(&path, s))
        .map_err(|e| error(format!("write {}: {e}", path.display())))?;
    Ok(path)
}

fn import_step(path: &std::path::Path) -> Result<Shape, Failure> {
    use monstertruck::step::load::Table;
    let s = std::fs::read_to_string(path).map_err(|e| error(format!("read {}: {e}", path.display())))?;
    let table = Table::from_step(&s).map_err(|e| error(format!("STEP parse: {e}")))?;
    let mut keys: Vec<_> = table.manifold_solid_brep.keys().copied().collect();
    keys.sort_unstable();
    let [k] = keys[..] else {
        return Err(error(format!("expected 1 manifold_solid_brep, found {}", keys.len())));
    };
    let cs = table
        .to_compressed_solid(&table.manifold_solid_brep[&k])
        .map_err(|e| error(format!("STEP import: {e}")))?;
    monstertruck::topology::Solid::extract(cs)
        .map(Shape::I)
        .map_err(|e| error(format!("STEP import: extract solid: {e}")))
}

fn roundtrip(row_case: &str, s: &Solid, file: &str, src_faces: Option<u32>) -> Row {
    let path = match export_step(s, file) {
        Ok(p) => p,
        Err(f) => return Row::outcome(KERNEL, row_case, f.status, Some(f.reason)),
    };
    let t0 = Instant::now();
    match import_step(&path) {
        Err(f) => {
            let mut r = Row::error(KERNEL, row_case, f.reason);
            r.note(format!("wrote {}", path.display()));
            r
        }
        Ok(shape) => {
            let mut row = row_from_shape(row_case, &shape, t0.elapsed().as_secs_f64() * 1e3);
            row.note(format!("wrote {}", path.display()));
            if let (Some(a), Some(b)) = (row.faces, src_faces) {
                if a != b {
                    row.fail(format!("face count after import {a} != source {b}"));
                }
            }
            row
        }
    }
}

fn k9_own(row_case: &str, src: &str) -> Row {
    let (src_row, shape) = match std::panic::catch_unwind(|| measure(src, src)) {
        Ok(x) => x,
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            return Row::error(KERNEL, row_case, format!("source case {src} not produced (it panics: {msg})"));
        }
    };
    match shape {
        // Export only a valid source: the OCCT adapter imports
        // `monstertruck-*.step` as a fallback for its K9c/d, so an invalid
        // (e.g. silently unfilleted) solid must never be written there.
        Some(Shape::M(_)) if src_row.status != Status::Pass => Row::error(
            KERNEL,
            row_case,
            format!(
                "source {src} is not a valid {src} ({:?}: {}); not exported",
                src_row.status,
                src_row.reason.unwrap_or_default()
            ),
        ),
        Some(Shape::M(s)) => roundtrip(row_case, &s, &format!("monstertruck-{src}.step"), src_row.faces),
        _ => Row::error(
            KERNEL,
            row_case,
            format!("source case {src} not produced ({:?}: {})", src_row.status, src_row.reason.unwrap_or_default()),
        ),
    }
}

fn k9_cross(row_case: &str, src: &str) -> Row {
    let other = "occt-cadrum";
    let path = step_path(&format!("{other}-{src}.step"));
    if !path.exists() {
        return Row::error(KERNEL, row_case, format!("pending: {} not found", path.display()));
    }
    let src_faces = read_jsonl(&results_dir().join(format!("{other}.jsonl")))
        .ok()
        .and_then(|rows| rows.into_iter().find(|r| r.case == src).and_then(|r| r.faces));
    let t0 = Instant::now();
    let mut row = match import_step(&path) {
        Err(f) => Row::outcome(KERNEL, row_case, Status::Error, Some(f.reason)),
        Ok(shape) => row_from_shape(row_case, &shape, t0.elapsed().as_secs_f64() * 1e3),
    };
    if let (Some(a), Some(b)) = (row.faces, src_faces.or(row.expected_faces)) {
        if a != b {
            row.fail(format!("face count after import {a} != source {b}"));
        }
    }
    row.note(format!("source kernel: {other} ({})", path.display()));
    row
}

fn k10(row_case: &str, src: &str) -> Row {
    let run = || {
        build(src).map(|(s, fails)| {
            let (mesh, _) = s.mesh();
            (check_mesh(&mesh), s.counts(), fails)
        })
    };
    let (a, b) = (run(), run());
    let (r1, r2) = match (a, b) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(f), _) | (_, Err(f)) => {
            return Row::outcome(KERNEL, row_case, f.status, Some(format!("{src} not produced: {}", f.reason)))
        }
    };
    let mut row = Row::from_mesh(KERNEL, row_case, &r1.0);
    row.faces = Some(r1.1 .0);
    row.edges = Some(r1.1 .1);
    for f in &r1.2 {
        row.fail(f.clone());
    }
    row.note(format!(
        "run1 volume {} faces/edges {:?}; run2 volume {} faces/edges {:?}",
        r1.0.volume, r1.1, r2.0.volume, r2.1
    ));
    if !(deterministic(r1.0.volume, r2.0.volume) && r1.1 == r2.1) {
        row.fail("runs disagree");
    } else if row.status != Status::Pass {
        row.fail(format!("runs agree, but {src} itself fails its checks"));
    }
    row
}

fn run_one(case: &str) -> Row {
    match case {
        "K9a" => k9_own(case, "K1"),
        "K9b" => k9_own(case, "K3"),
        "K9c" => k9_cross(case, "K1"),
        "K9d" => k9_cross(case, "K3"),
        c if c.starts_with("K10:") => k10(c, &c[4..]),
        c => measure(c, c).0,
    }
}
