//! truck adapter for the Phase 1 kernel bake-off (tasks 1.6–1.7).
//!
//! Throwaway spike code. Method and cases: `docs/specs/kernel-benchmark.md`.
//! Every case runs in a child process (`run_case_isolated`), so a panic or
//! abort inside truck is recorded instead of killing the run.

mod fgeom;

use std::collections::HashSet;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::time::Instant;

use kernel_bench_common::analytic::{A, B, C, K7_HOLE_CENTERS};
use kernel_bench_common::tol::{deterministic, CHORDAL_TOL_MM};
use kernel_bench_common::{
    check_mesh, child_case, emit_child_row, read_jsonl, results_dir, run_case, run_case_isolated,
    time_median, write_results, Mesh, Row, Status,
};
use truck_meshalgo::prelude::{MeshableShape, MeshedShape, RobustMeshableShape};
use truck_modeling::{builder, Point3, Rad, Solid, Vector3};
use truck_shapeops::fillet::fillet_with_side;

use fgeom::{to_fsolid, FEdge, FShell, FSolid};

const KERNEL: &str = "truck";
/// Tolerance handed to `truck_shapeops::{and, or}` (intersection-curve
/// approximation), mm. Override with `KBENCH_TRUCK_BOOL_TOL` for experiments.
fn bool_tol() -> f64 {
    std::env::var("KBENCH_TRUCK_BOOL_TOL").ok().and_then(|s| s.parse().ok()).unwrap_or(0.01)
}
/// Tolerance handed to `fillet_with_side` (fillet-surface approximation), mm.
const FILLET_TOL: f64 = 1e-3;
/// Geometric tolerance for picking edges by position, mm.
const PICK_TOL: f64 = 1e-6;
/// `rsweep` division for full revolutions (truck's minimum is 2; truck's own
/// boolean test uses 3). Override with `KBENCH_TRUCK_DIVISION`.
fn full_rev_division() -> usize {
    std::env::var("KBENCH_TRUCK_DIVISION").ok().and_then(|s| s.parse().ok()).unwrap_or(2)
}

const TRUCK_REV: &str = "ricosjp/truck@f635820 (master 2026-12-14; truck-modeling 0.6.0, truck-shapeops 0.4.0, truck-meshalgo 0.4.0, truck-stepio 0.3.0 by Cargo.toml version)";

/// Per-kernel notes recorded on the K1 row (see spec, "Also recorded").
const KERNEL_NOTES: &[&str] = &[
    TRUCK_REV,
    "crates.io truck-shapeops 0.4.0 has no fillet module; fillets use unreleased master `truck_shapeops::fillet::fillet_with_side` (single edge, both end vertices on exactly 3 faces; multi-edge prototype is commented out)",
    "provenance: none. No generated/modified/deleted history in truck-topology/-shapeops/-modeling; Face/Edge IDs are Arc pointer addresses (not persistent across runs or across ops)",
    "no B-rep mass properties: brep_volume is null (truck-meshalgo CalcVolume is mesh-only)",
    "CPU contended by other agents during the run: timings are indicative only",
    "clean release build (local, deps downloaded, load ~20 on 10 cores): 24.0 s wall, 138 CPU-s; pure Rust; truck is a git dependency (repo clone on clean CI)",
    "stripped release binary 4,061,656 B = +3.7 MB vs spikes/hello (342,920 B); harness-only probe is 445,848 B, so the kernel adds ~+3.6 MB",
];

fn main() {
    if let Some(case) = child_case() {
        let row = run_case(KERNEL, &case, || run_one(&case));
        emit_child_row(&row);
        return;
    }
    let base = [
        "K1", "K2", "K3", "K4", "K5", "K6a", "K6b", "K7", "K8a", "K8b",
    ];
    let mut cases: Vec<String> = base.iter().map(|s| s.to_string()).collect();
    cases.extend(["K9a", "K9b", "K9c", "K9d"].map(String::from));
    cases.extend(base.iter().map(|c| format!("K10:{c}")));
    cases.extend(["K11a", "K11b", "K11c"].map(String::from));
    // Optional filter: `cargo run --release -- K1 K3`.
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
        // The provenance probe runs a boolean, so isolate it too.
        let probe = run_case_isolated(KERNEL, "PROBE");
        k1.note(probe.reason.unwrap_or_else(|| "provenance probe produced no result".into()));
    }
    if filter.is_empty() {
        match write_results(KERNEL, &rows) {
            Ok(p) => eprintln!("wrote {}", p.display()),
            Err(e) => eprintln!("write_results failed: {e}"),
        }
    }
}

// ---------------------------------------------------------------- failures

/// A case that produced no solid.
#[derive(Debug, Clone)]
struct Failure {
    status: Status,
    reason: String,
}

fn none(reason: impl Into<String>) -> Failure {
    Failure { status: Status::None, reason: reason.into() }
}
fn error(reason: impl Into<String>) -> Failure {
    Failure { status: Status::Error, reason: reason.into() }
}

// ------------------------------------------------------------------ shapes

/// A built solid, in whichever geometry type the construction needed.
enum Shape {
    /// Plain `truck_modeling` geometry.
    M(Solid),
    /// Fillet-capable geometry (see `fgeom`).
    F(FSolid),
    /// Imported from STEP (truck-stepio geometry).
    I(truck_topology::Solid<
        Point3,
        truck_stepio::r#in::step_geometry::Curve3D,
        truck_stepio::r#in::step_geometry::Surface,
    >),
}

fn counts<C, S>(s: &truck_topology::Solid<Point3, C, S>) -> (u32, u32) {
    let faces = s.face_iter().count() as u32;
    let edges = s.edge_iter().map(|e| e.id()).collect::<HashSet<_>>().len() as u32;
    (faces, edges)
}

/// Convert a truck tessellation into the harness mesh. Returns the mesh and
/// the number of faces truck failed to tessellate (`None` surfaces).
fn to_mesh<C>(
    meshed: &truck_topology::Solid<Point3, C, Option<truck_meshalgo::prelude::PolygonMesh>>,
) -> (Mesh, usize)
where
    truck_topology::Solid<Point3, C, Option<truck_meshalgo::prelude::PolygonMesh>>: MeshedShape,
{
    let failed = meshed.face_iter().filter(|f| f.surface().is_none()).count();
    let poly = meshed.to_polygon();
    let positions = poly.positions().iter().map(|p| [p.x, p.y, p.z]).collect();
    let indices = poly
        .faces()
        .triangle_iter()
        .map(|t| [t[0].pos as u32, t[1].pos as u32, t[2].pos as u32])
        .collect();
    (Mesh { positions, indices }, failed)
}

impl Shape {
    fn counts(&self) -> (u32, u32) {
        match self {
            Shape::M(s) => counts(s),
            Shape::F(s) => counts(s),
            Shape::I(s) => counts(s),
        }
    }
    /// Tessellate at the spec's chordal tolerance.
    fn mesh(&self) -> (Mesh, usize) {
        match self {
            Shape::M(s) => to_mesh(&s.triangulation(CHORDAL_TOL_MM)),
            Shape::F(s) => to_mesh(&s.triangulation(CHORDAL_TOL_MM)),
            // truck's own step-to-mesh example uses the robust variant for imports.
            Shape::I(s) => to_mesh(&s.robust_triangulation(CHORDAL_TOL_MM)),
        }
    }
}

// --------------------------------------------------------------- primitives

fn p3(x: f64, y: f64, z: f64) -> Point3 { Point3::new(x, y, z) }

/// Axis-aligned box via `primitive::cuboid` (all faces have orientation
/// `true`). A `tsweep`-built box has inverted faces, and `fillet_with_side`
/// panics ("This wire is not closed", `create_new_side`'s `!orientation()`
/// branch) when a side face is inverted.
fn box_solid(min: [f64; 3], max: [f64; 3]) -> Solid {
    if std::env::var_os("KBENCH_TRUCK_TSWEEP_BOX").is_some() {
        // Diagnostic only.
        let v = builder::vertex(p3(min[0], min[1], min[2]));
        let e = builder::tsweep(&v, Vector3::new(max[0] - min[0], 0.0, 0.0));
        let f = builder::tsweep(&e, Vector3::new(0.0, max[1] - min[1], 0.0));
        return builder::tsweep(&f, Vector3::new(0.0, 0.0, max[2] - min[2]));
    }
    let bb = truck_modeling::BoundingBox::from_iter([p3(min[0], min[1], min[2]), p3(max[0], max[1], max[2])]);
    truck_modeling::primitive::cuboid(bb)
}

fn base_box() -> Solid { box_solid([0.0; 3], [A, B, C]) }

/// Cylinder of radius `r`, axis along z through (cx, cy), z ∈ [z0, z1].
fn cylinder(cx: f64, cy: f64, r: f64, z0: f64, z1: f64) -> Result<Solid, Failure> {
    let v = builder::vertex(p3(cx + r, cy, z0));
    let w = builder::rsweep(&v, p3(cx, cy, z0), Vector3::unit_z(), Rad(TAU), full_rev_division());
    let f = builder::try_attach_plane(&[w]).map_err(|e| error(format!("try_attach_plane: {e:?}")))?;
    Ok(builder::tsweep(&f, Vector3::new(0.0, 0.0, z1 - z0)))
}

fn difference(a: &Solid, b: &Solid) -> Result<Solid, Failure> {
    let mut nb = b.clone();
    nb.not();
    truck_shapeops::and(a, &nb, bool_tol()).ok_or_else(|| none("truck_shapeops::and (difference) returned None"))
}

// ----------------------------------------------------------------- fillets

/// Edge selector: a straight edge lying on the line through `p` along `d`.
fn on_line(p: [f64; 3], d: [f64; 3]) -> impl Fn(&FEdge) -> bool {
    let p = p3(p[0], p[1], p[2]);
    let d = Vector3::new(d[0], d[1], d[2]);
    move |e: &FEdge| {
        let dist = |q: Point3| {
            use truck_modeling::InnerSpace;
            let v = q - p;
            (v - d * v.dot(d)).magnitude()
        };
        edge_samples(e).iter().all(|q| dist(*q) < PICK_TOL)
    }
}

/// Edge selector: an edge on the circle z = `z`, radius `r` about (cx, cy).
fn on_circle(cx: f64, cy: f64, r: f64, z: f64) -> impl Fn(&FEdge) -> bool {
    move |e: &FEdge| {
        edge_samples(e).iter().all(|q| {
            (q.z - z).abs() < PICK_TOL && ((q.x - cx).hypot(q.y - cy) - r).abs() < PICK_TOL * 10.0
        })
    }
}

/// End points plus the parametric midpoint of an edge.
fn edge_samples(e: &FEdge) -> [Point3; 3] {
    use truck_geometry::prelude::{BoundedCurve, ParametricCurve};
    let c = e.curve();
    let (t0, t1) = c.range_tuple();
    [e.front().point(), e.back().point(), c.subs(0.5 * (t0 + t1))]
}

/// Fillet one edge with `fillet_with_side` and splice the result into the
/// shell (the procedure of truck's own `fillet_cube` test).
fn fillet_one(
    shell: &mut FShell,
    label: &str,
    select: &dyn Fn(&FEdge) -> bool,
    r: f64,
) -> Result<(), Failure> {
    let matches: Vec<FEdge> = {
        let mut seen = HashSet::new();
        shell.edge_iter().filter(|e| seen.insert(e.id()) && select(e)).collect()
    };
    let edge = match matches.as_slice() {
        [e] => e.clone(),
        [] => return Err(error(format!("{label}: edge not found in the shell"))),
        many => {
            return Err(error(format!(
                "unsupported: {label} is split into {} edges; truck fillets one edge at a time and does not support continuous (tangent-chained) edges",
                many.len()
            )))
        }
    };
    let id = edge.id();
    let fidx: Vec<usize> = shell
        .face_iter()
        .enumerate()
        .filter(|(_, f)| f.edge_iter().any(|e| e.id() == id))
        .map(|(i, _)| i)
        .collect();
    let [mut i0, mut i1] = fidx[..] else {
        return Err(error(format!("{label}: edge bounds {} faces, expected 2", fidx.len())));
    };
    if std::env::var_os("KBENCH_TRUCK_SWAP").is_some() {
        std::mem::swap(&mut i0, &mut i1);
    }
    let oriented = shell[i0]
        .edge_iter()
        .find(|e| e.id() == id)
        .ok_or_else(|| error(format!("{label}: edge vanished")))?;
    let (v0, v1) = (oriented.front().clone(), oriented.back().clone());
    let side = |v: &truck_topology::Vertex<Point3>| -> Result<Option<usize>, Failure> {
        let s: Vec<usize> = shell
            .face_iter()
            .enumerate()
            .filter(|(i, f)| *i != i0 && *i != i1 && f.vertex_iter().any(|x| x.id() == v.id()))
            .map(|(i, _)| i)
            .collect();
        match s[..] {
            [] => Ok(None),
            [i] => Ok(Some(i)),
            _ => Err(error(format!(
                "unsupported: {label}: end vertex touches {} faces; truck fillets need exactly 3 faces at each end vertex",
                s.len() + 2
            ))),
        }
    };
    let (s0, s1) = (side(&v0)?, side(&v1)?);
    if std::env::var_os("KBENCH_TRUCK_DEBUG").is_some() {
        let o = |i: usize| shell[i].orientation();
        eprintln!(
            "fillet {label}: faces {i0}({}) {i1}({}) sides {s0:?} {s1:?} v0 {:?} v1 {:?} side orient {:?} {:?}",
            o(i0), o(i1), v0.point(), v1.point(), s0.map(o), s1.map(o)
        );
    }
    if s0.is_some() && s0 == s1 {
        return Err(error(format!(
            "unsupported: {label}: both ends adjoin the same side face (closed edge loop); truck does not support continuous edges"
        )));
    }
    let res = fillet_with_side(
        &shell[i0],
        &shell[i1],
        id,
        s0.map(|i| &shell[i]),
        s1.map(|i| &shell[i]),
        r,
        FILLET_TOL,
    )
    .ok_or_else(|| none(format!("{label}: fillet_with_side returned None")))?;
    if (s0.is_some() && res.side0.is_none()) || (s1.is_some() && res.side1.is_none()) {
        return Err(none(format!("{label}: fillet_with_side could not trim a side face")));
    }
    shell[i0] = res.simple_fillet.face0;
    shell[i1] = res.simple_fillet.face1;
    if let (Some(i), Some(f)) = (s0, res.side0) {
        shell[i] = f;
    }
    if let (Some(i), Some(f)) = (s1, res.side1) {
        shell[i] = f;
    }
    shell.push(res.simple_fillet.fillet);
    Ok(())
}

type Selector = Box<dyn Fn(&FEdge) -> bool>;

/// Rewrite every face with `orientation() == false` as the geometrically
/// identical face (oriented boundary wires, inverted surface, orientation
/// `true`). Same edges, same vertices, same point set and normals: this only
/// works around a truck bug: `fillet_with_side` panics ("This wire is not
/// closed") when a side face is inverted, which `tsweep` and booleans produce.
/// Disable with `KBENCH_TRUCK_NO_NORMALIZE` to reproduce the panic.
fn normalize_orientation(shell: &mut FShell) -> Result<(), Failure> {
    if std::env::var_os("KBENCH_TRUCK_NO_NORMALIZE").is_some() {
        return Ok(());
    }
    for i in 0..shell.len() {
        if !shell[i].orientation() {
            let f = &shell[i];
            let nf = truck_topology::Face::try_new(f.boundaries(), f.oriented_surface())
                .map_err(|e| error(format!("normalize face {i}: {e:?}")))?;
            shell[i] = nf;
        }
    }
    Ok(())
}

/// Fillet `edges` one after another, then re-validate the shell as a solid.
fn fillet_all(solid: &Solid, edges: &[(String, Selector, f64)]) -> Result<Shape, Failure> {
    let mut boundaries = to_fsolid(solid).into_boundaries();
    let mut shell = match boundaries.len() {
        1 => boundaries.remove(0),
        n => return Err(error(format!("expected 1 shell, got {n}"))),
    };
    normalize_orientation(&mut shell)?;
    for (label, sel, r) in edges {
        fillet_one(&mut shell, label, sel.as_ref(), *r)?;
    }
    FSolid::try_new(vec![shell])
        .map(Shape::F)
        .map_err(|e| error(format!("filleted shell is not a valid solid: {e:?}")))
}

/// The 12 edges of the base box.
fn box_edges(r: f64) -> Vec<(String, Selector, f64)> {
    let mut v: Vec<(String, Selector, f64)> = Vec::new();
    for (y, z) in [(0.0, 0.0), (B, 0.0), (0.0, C), (B, C)] {
        v.push((format!("x-edge y={y} z={z}"), Box::new(on_line([0.0, y, z], [1.0, 0.0, 0.0])), r));
    }
    for (x, z) in [(0.0, 0.0), (A, 0.0), (0.0, C), (A, C)] {
        v.push((format!("y-edge x={x} z={z}"), Box::new(on_line([x, 0.0, z], [0.0, 1.0, 0.0])), r));
    }
    for (x, y) in [(0.0, 0.0), (A, 0.0), (0.0, B), (A, B)] {
        v.push((format!("z-edge x={x} y={y}"), Box::new(on_line([x, y, 0.0], [0.0, 0.0, 1.0])), r));
    }
    v
}

// ------------------------------------------------------------------- cases

fn k2_solid() -> Result<Solid, Failure> {
    difference(&base_box(), &cylinder(20.0, 15.0, 5.0, -1.0, 21.0)?)
}

fn l_bracket() -> Result<Solid, Failure> {
    // Clockwise in (x, z) so the attached plane's normal is +y, the
    // extrusion direction (truck does not fix orientation itself).
    let pts = [(0.0, 30.0), (5.0, 30.0), (5.0, 5.0), (40.0, 5.0), (40.0, 0.0), (0.0, 0.0)];
    let vs: Vec<_> = pts.iter().map(|&(x, z)| builder::vertex(p3(x, 0.0, z))).collect();
    let wire: truck_modeling::Wire =
        (0..vs.len()).map(|i| builder::line(&vs[i], &vs[(i + 1) % vs.len()])).collect();
    let face = builder::try_attach_plane(&[wire]).map_err(|e| error(format!("try_attach_plane: {e:?}")))?;
    Ok(builder::tsweep(&face, Vector3::new(0.0, 20.0, 0.0)))
}

/// Build the solid for a base case (K1–K8b, K11*).
fn build(case: &str) -> Result<Shape, Failure> {
    match case {
        "K1" => fillet_all(&base_box(), &box_edges(3.0)),
        "K2" => k2_solid().map(Shape::M),
        "K3" => {
            let k2 = k2_solid()?;
            let sel: Selector = Box::new(on_circle(20.0, 15.0, 5.0, C));
            // The top hole edge may consist of several arcs; fillet them all.
            let f = to_fsolid(&k2);
            let mut seen = HashSet::new();
            let arcs = f.edge_iter().filter(|e| seen.insert(e.id()) && sel(e)).count();
            if arcs == 0 {
                return Err(error("top hole edge not found"));
            }
            let edges: Vec<(String, Selector, f64)> = (0..arcs)
                .map(|i| {
                    // Each pass picks whichever matching arc remains unfilleted.
                    let s: Selector = Box::new(on_circle(20.0, 15.0, 5.0, C));
                    (format!("top hole arc {}/{arcs}", i + 1), s, 1.0)
                })
                .collect();
            if arcs > 1 {
                // fillet_one refuses an ambiguous selector; pick arcs one by one.
                let mut boundaries = f.into_boundaries();
                let mut shell = boundaries.remove(0);
                normalize_orientation(&mut shell)?;
                for (label, _, r) in &edges {
                    let next = {
                        let mut seen = HashSet::new();
                        shell
                            .edge_iter()
                            .find(|e| seen.insert(e.id()) && on_circle(20.0, 15.0, 5.0, C)(e))
                            .map(|e| e.id())
                    };
                    let Some(id) = next else {
                        return Err(error(format!("{label}: no unfilleted arc left")));
                    };
                    fillet_one(&mut shell, label, &move |e: &FEdge| e.id() == id, *r)?;
                }
                return FSolid::try_new(vec![shell])
                    .map(Shape::F)
                    .map_err(|e| error(format!("filleted shell is not a valid solid: {e:?}")));
            }
            fillet_all(&k2, &edges)
        }
        "K4" => Err(error(
            "unsupported: truck has no solid shell/hollow/thicken operation (truck-geometry master only has an `Offset` surface decorator, no topological shelling)",
        )),
        "K5" => Err(error(
            "unsupported: truck has no 3D edge chamfer (unreleased truck-drafting has only 2D wire-corner chamfer; chamfering a profile or cutting a wedge would be an alternative construction, a fail per the spec)",
        )),
        "K6a" | "K6b" => {
            // Sweep z first, then x: the face normal z × x = +y points along
            // the revolution direction at x > 0. truck does not fix
            // orientation itself; the other order (normal −y) silently
            // yields an inside-out solid (negative volume).
            let v = builder::vertex(p3(5.0, 0.0, 0.0));
            let e = builder::tsweep(&v, Vector3::new(0.0, 0.0, 20.0));
            let f = builder::tsweep(&e, Vector3::new(5.0, 0.0, 0.0));
            let s: Solid = if case == "K6a" {
                builder::rsweep(&f, Point3::new(0.0, 0.0, 0.0), Vector3::unit_z(), Rad(TAU), full_rev_division())
            } else {
                builder::rsweep(&f, Point3::new(0.0, 0.0, 0.0), Vector3::unit_z(), Rad(FRAC_PI_2), 1)
            };
            Ok(Shape::M(s))
        }
        "K7" => {
            let mut s = base_box();
            for (i, [x, y]) in K7_HOLE_CENTERS.into_iter().enumerate() {
                s = difference(&s, &cylinder(x, y, 2.0, -1.0, 21.0)?).map_err(|f| Failure {
                    reason: format!("hole {} of 5 at x={x}: {}", i + 1, f.reason),
                    ..f
                })?;
            }
            Ok(Shape::M(s))
        }
        "K8a" => {
            let l = l_bracket()?;
            let edges: Vec<(String, Selector, f64)> = vec![
                ("heel x=0 z=0".into(), Box::new(on_line([0.0, 0.0, 0.0], [0.0, 1.0, 0.0])), 8.0),
                ("inner x=5 z=5".into(), Box::new(on_line([5.0, 0.0, 5.0], [0.0, 1.0, 0.0])), 3.0),
                ("free end x=40 z=0".into(), Box::new(on_line([40.0, 0.0, 0.0], [0.0, 1.0, 0.0])), 2.0),
                ("free end x=40 z=5".into(), Box::new(on_line([40.0, 0.0, 5.0], [0.0, 1.0, 0.0])), 2.0),
            ];
            fillet_all(&l, &edges)
        }
        "K8b" => {
            let edges: Vec<(String, Selector, f64)> = vec![
                ("x-edge at origin".into(), Box::new(on_line([0.0; 3], [1.0, 0.0, 0.0])), 3.0),
                ("y-edge at origin".into(), Box::new(on_line([0.0; 3], [0.0, 1.0, 0.0])), 3.0),
                ("z-edge at origin".into(), Box::new(on_line([0.0; 3], [0.0, 0.0, 1.0])), 3.0),
            ];
            fillet_all(&base_box(), &edges)
        }
        "K11a" => fillet_all(&base_box(), &box_edges(15.0)),
        "K11b" => truck_shapeops::or(&base_box(), &box_solid([20.0, 0.0, 0.0], [60.0, 30.0, 20.0]), bool_tol())
            .map(Shape::M)
            .ok_or_else(|| none("truck_shapeops::or returned None")),
        "K11c" => difference(&base_box(), &box_solid([10.0, 10.0, 10.0], [30.0, 30.0, 20.0])).map(Shape::M),
        // Diagnostic only (never in the results): `X:cx:cy:r` = box minus one
        // through-hole.
        // Diagnostic only: truck's own `punched_cube` test scaled by `k`:
        // `U:k:r` = (k-cube) minus a cylinder of radius r·k at the centre.
        c if c.starts_with("U:") => {
            let v: Vec<f64> = c[2..].split(':').filter_map(|t| t.parse().ok()).collect();
            let [k, r] = v[..] else { return Err(error("bad U case")) };
            let bx = box_solid([0.0; 3], [k, k, k]);
            difference(&bx, &cylinder(0.5 * k, 0.5 * k, r * k, -0.5 * k, 1.5 * k)?).map(Shape::M)
        }
        c if c.starts_with("X:") => {
            let v: Vec<f64> = c[2..].split(':').filter_map(|t| t.parse().ok()).collect();
            let [cx, cy, r] = v[..] else { return Err(error("bad X case")) };
            difference(&base_box(), &cylinder(cx, cy, r, -1.0, 21.0)?).map(Shape::M)
        }
        _ => Err(error(format!("unknown case {case}"))),
    }
}

/// Seam-split / construction notes per case.
fn case_notes(case: &str) -> Vec<String> {
    let mut n = Vec::new();
    match case {
        "K2" | "K3" | "K7" => n.push(format!(
            "hole cylinders built by whole rsweep (division {}): each wall is split into {} faces at seams; boolean tol {} mm",
            full_rev_division(),
            full_rev_division(),
            bool_tol()
        )),
        "K6a" => n.push(format!("whole rsweep needs division >= 2: every face is split in {}", full_rev_division())),
        "K11b" | "K11c" => n.push(format!("boolean tol {} mm", bool_tol())),
        _ => {}
    }
    if case == "K7" {
        n.push("no native pattern op in truck: five sequential differences".into());
    }
    if matches!(case, "K1" | "K3" | "K8a" | "K8b" | "K11a") {
        n.push(format!(
            "sequential single-edge fillet_with_side (tol {FILLET_TOL} mm) on adapter-owned geometry enums (truck_modeling::Curve/Surface cannot hold fillet surfaces)"
        ));
        n.push("workaround: faces with orientation()==false are rewritten as the identical face with orientation true before filleting; without it fillet_with_side panics ('This wire is not closed') whenever a side face is inverted".into());
    }
    n
}

/// Build, time, tessellate and check one base case.
fn measure(case: &str, row_case: &str) -> (Row, Option<Shape>) {
    let (op_ms, res) = time_median(5, || build(case));
    let shape = match res {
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
    let t0 = Instant::now();
    let (mesh, failed_faces) = shape.mesh();
    let tess_ms = t0.elapsed().as_secs_f64() * 1e3;
    let check = check_mesh(&mesh);
    let mut row = Row::from_mesh(KERNEL, row_case, &check);
    let (faces, edges) = shape.counts();
    row.faces = Some(faces);
    row.edges = Some(edges);
    row.op_ms_median = Some(op_ms);
    row.tess_ms = Some(tess_ms);
    if failed_faces > 0 {
        row.fail(format!("{failed_faces} face(s) failed to tessellate"));
    }
    for n in case_notes(case) {
        row.note(n);
    }
    if matches!(case, "K8a" | "K8b") {
        if let Some(ef) = row.expected_faces {
            if faces != ef {
                row.fail(format!("face count {faces} != expected {ef}"));
            }
        }
    }
    if case == "K11a" {
        row.fail("returned a solid for an impossible fillet (r = 15 > c/2)");
    }
    (row, Some(shape))
}

// -------------------------------------------------------------------- STEP

fn step_path(name: &str) -> PathBuf { results_dir().join("step").join(name) }

fn export_step(solid: &Solid, name: &str) -> Result<PathBuf, Failure> {
    use truck_stepio::out;
    let compressed = solid.compress();
    let s = out::StepDisplay::new(
        out::StepHeaderDescriptor {
            organization_system: "cadApp kernel-bench (truck)".to_owned(),
            ..Default::default()
        },
        out::StepDesign::from_model(out::StepModel::from(&compressed)),
    )
    .to_string();
    let path = step_path(name);
    std::fs::create_dir_all(path.parent().unwrap_or(&results_dir()))
        .and_then(|_| std::fs::write(&path, s))
        .map_err(|e| error(format!("write {}: {e}", path.display())))?;
    Ok(path)
}

fn import_step(path: &std::path::Path) -> Result<Shape, Failure> {
    use truck_stepio::r#in::Table;
    let s = std::fs::read_to_string(path).map_err(|e| error(format!("read {}: {e}", path.display())))?;
    let table = Table::from_step(&s).ok_or_else(|| error("STEP parse failed (Table::from_step returned None)"))?;
    let mut keys: Vec<_> = table.manifold_solid_brep.keys().copied().collect();
    keys.sort_unstable();
    let [k] = keys[..] else {
        return Err(error(format!("expected 1 manifold_solid_brep, found {}", keys.len())));
    };
    let cs = table
        .to_compressed_solid(&table.manifold_solid_brep[&k])
        .map_err(|e| error(format!("STEP import: {e}")))?;
    // Note: meshing the CompressedShell directly (as truck's step-to-mesh
    // example does) was tried as a diagnostic; on these files it either gave
    // a non-watertight, negative-volume mesh or recursed in
    // `sub_parameter_division` for minutes, so it is not used.
    truck_topology::Solid::extract(cs)
        .map(Shape::I)
        .map_err(|e| error(format!("STEP import: Solid::extract failed: {e:?}")))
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

/// K9a/b: own round trip of K1/K3.
fn k9_own(row_case: &str, src: &str) -> Row {
    let mut row = k9_own_inner(row_case, src);
    // Informational: does truck's STEP round trip work at all? Use K2 (no fillet).
    if let Ok(k2) = k2_solid() {
        let r = roundtrip("K2", &k2, "truck-K2.step", Some(counts(&k2).0));
        row.note(format!(
            "info: own STEP round trip of K2 (analytic, unfilleted) -> {:?}, rel_err {:?}, watertight {:?}, faces {:?}{}",
            r.status,
            r.rel_err,
            r.watertight,
            r.faces,
            r.reason.map(|x| format!(", {x}")).unwrap_or_default()
        ));
    }
    row
}

fn k9_own_inner(row_case: &str, src: &str) -> Row {
    let built = std::panic::catch_unwind(|| measure(src, src));
    let (src_row, shape) = match built {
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
        None => Row::error(
            KERNEL,
            row_case,
            format!("source case {src} not produced ({:?}: {})", src_row.status, src_row.reason.unwrap_or_default()),
        ),
        Some(Shape::F(_)) => Row::error(
            KERNEL,
            row_case,
            format!("unsupported: truck-stepio cannot write the fillet geometry of {src} (ApproxFilletSurface has no StepSurface impl)"),
        ),
        Some(Shape::M(s)) => roundtrip(row_case, &s, &format!("truck-{src}.step"), src_row.faces),
        Some(Shape::I(_)) => Row::error(KERNEL, row_case, "unexpected imported shape"),
    }
}

fn roundtrip(row_case: &str, s: &Solid, file: &str, src_faces: Option<u32>) -> Row {
    let path = match export_step(s, file) {
        Ok(p) => p,
        Err(f) => return Row::outcome(KERNEL, row_case, f.status, Some(f.reason)),
    };
    let t0 = Instant::now();
    match import_step(&path) {
        Err(f) => Row::outcome(KERNEL, row_case, Status::Error, Some(f.reason)),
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

/// K9c/d: import the other kernel's STEP.
fn k9_cross(row_case: &str, src: &str) -> Row {
    let other = "occt-cadrum";
    let path = step_path(&format!("{other}-{src}.step"));
    if !path.exists() {
        return Row::error(KERNEL, row_case, format!("pending: {} not found (OCCT adapter has not written it yet)", path.display()));
    }
    let src_faces = read_jsonl(&results_dir().join(format!("{other}.jsonl")))
        .ok()
        .and_then(|rows| rows.into_iter().find(|r| r.case == src).and_then(|r| r.faces));
    let t0 = Instant::now();
    let mut row = match import_step(&path) {
        Err(f) => Row::outcome(KERNEL, row_case, Status::Error, Some(f.reason)),
        Ok(shape) => row_from_shape(row_case, &shape, t0.elapsed().as_secs_f64() * 1e3),
    };
    let want = src_faces.or(row.expected_faces);
    if let (Some(a), Some(b)) = (row.faces, want) {
        if a != b {
            row.fail(format!("face count after import {a} != source {b}"));
        }
    }
    row.note(format!("source kernel: {other} ({})", path.display()));
    row.note("imported with robust_triangulation (as in truck's step-to-mesh example)");
    row
}

// ------------------------------------------------------------- K10 + probe

fn k10(row_case: &str, src: &str) -> Row {
    let run = || {
        let shape = build(src);
        shape.map(|s| {
            let (mesh, _) = s.mesh();
            (check_mesh(&mesh), s.counts())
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
    let same = deterministic(r1.0.volume, r2.0.volume) && r1.1 == r2.1;
    row.note(format!(
        "run1 volume {} faces/edges {:?}; run2 volume {} faces/edges {:?}",
        r1.0.volume, r1.1, r2.0.volume, r2.1
    ));
    if !same {
        row.fail("runs disagree");
    } else if row.status != Status::Pass {
        row.fail(format!("runs agree, but {src} itself fails its checks"));
    }
    row
}

/// Do face IDs survive a boolean? (provenance probe for the K1 notes)
fn id_probe() -> String {
    let bx = base_box();
    let Ok(cyl) = cylinder(20.0, 15.0, 5.0, -1.0, 21.0) else { return "id probe: cylinder failed".into() };
    let ids: HashSet<_> = bx.face_iter().chain(cyl.face_iter()).map(|f| f.id()).collect();
    match difference(&bx, &cyl) {
        Ok(k2) => {
            let kept = k2.face_iter().filter(|f| ids.contains(&f.id())).count();
            format!(
                "provenance probe: after K2's boolean, {kept} of {} result faces keep an input FaceID",
                k2.face_iter().count()
            )
        }
        Err(f) => format!("id probe: boolean failed: {}", f.reason),
    }
}

fn run_one(case: &str) -> Row {
    match case {
        // Diagnostic only: `RT:K2` = STEP round trip of K2 with per-step timing.
        "RT:K2" => {
            let t = Instant::now();
            let k2 = match k2_solid() { Ok(s) => s, Err(f) => return Row::error(KERNEL, case, f.reason) };
            eprintln!("built K2 {:.1}s", t.elapsed().as_secs_f64());
            let path = match export_step(&k2, "truck-K2.step") { Ok(p) => p, Err(f) => return Row::error(KERNEL, case, f.reason) };
            eprintln!("exported {:.1}s", t.elapsed().as_secs_f64());
            let shape = match import_step(&path) { Ok(s) => s, Err(f) => return Row::error(KERNEL, case, f.reason) };
            eprintln!("imported {:.1}s faces/edges {:?}", t.elapsed().as_secs_f64(), shape.counts());
            let r = row_from_shape(case, &shape, 0.0);
            eprintln!("meshed {:.1}s", t.elapsed().as_secs_f64());
            r
        }
        "K9a" => k9_own(case, "K1"),
        "K9b" => k9_own(case, "K3"),
        "K9c" => k9_cross(case, "K1"),
        "K9d" => k9_cross(case, "K3"),
        c if c.starts_with("K10:") => k10(c, &c[4..]),
        "PROBE" => Row::outcome(KERNEL, case, Status::None, Some(id_probe())),
        c => measure(c, c).0,
    }
}
