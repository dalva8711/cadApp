//! Shared code for the sketch-solver spike (Phase 1, tasks 1.15-1.16).
//!
//! This is the **measurement and correctness-checking code** that every solver adapter uses, so
//! that all candidates are judged by identical logic:
//! - [`Sketch::load`] parses the shared S1-S5 JSON cases into a canonical variable layout.
//! - [`Sketch::check`] is a **solver-independent** residual checker: it re-states each constraint
//!   geometrically (unsigned distances, true angles) and never calls solver code.
//! - [`perturb`], [`Stats`], [`max_jump`], and [`ref_error`] implement the sweep, timing and
//!   stability metrics.
//!
//! Canonical layout: point `i` owns variables `2i` (x) and `2i+1` (y); circle `j` owns the radius
//! variable `2 * n_points + j`. Arcs are (center, start, end) points, CCW from start to end, with
//! the implicit equation |start - center| = |end - center|. Units: mm and radians internally.

pub mod bench;

use serde::Deserialize;
use std::collections::HashMap;

/// Pass threshold for the convergence gate (max absolute residual, mm or rad).
pub const RESIDUAL_GATE: f64 = 1e-9;
/// Stability gate: non-dragged points may not move more than this per drag step (mm).
pub const JUMP_GATE_MM: f64 = 1.0;
/// Hard gate on p95 drag-step time (ms).
pub const DRAG_P95_GATE_MS: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    Arc(usize),
    Circle(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub p0: usize,
    pub p1: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Arc {
    pub c: usize,
    pub s: usize,
    pub e: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Circle {
    pub c: usize,
}

/// A resolved constraint (indices into the sketch's point/line/curve tables).
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Coincident(usize, usize),
    Horizontal(usize),
    Vertical(usize),
    Parallel(usize, usize),
    Perpendicular(usize, usize),
    TangentLineCurve(usize, Curve),
    TangentCurveCurve(Curve, Curve),
    EqualLines(usize, usize),
    EqualCurves(Curve, Curve),
    DistPP(usize, usize, f64),
    DistPL(usize, usize, f64),
    Radius(Curve, f64),
    /// Oriented angle from line a to line b, radians.
    Angle(usize, usize, f64),
    Fixed(usize, f64, f64),
}

#[derive(Debug, Clone)]
pub struct Constraint {
    pub id: String,
    pub kind: Kind,
}

#[derive(Debug, Clone)]
pub struct Drag {
    pub point: usize,
    pub start_from_solved: bool,
    pub path: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Expected {
    pub dof: i64,
    pub redundant: Vec<String>,
    pub conflicting: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Sketch {
    pub name: String,
    pub point_ids: Vec<String>,
    pub lines: Vec<Line>,
    pub line_ids: Vec<String>,
    pub arcs: Vec<Arc>,
    pub arc_ids: Vec<String>,
    pub circles: Vec<Circle>,
    pub circle_ids: Vec<String>,
    pub constraints: Vec<Constraint>,
    /// Initial guess in canonical layout.
    pub x0: Vec<f64>,
    /// Exact design values (canonical layout) when the solution is unique.
    pub reference: Option<Vec<f64>>,
    pub drag: Option<Drag>,
    pub expected: Expected,
}

#[derive(Debug)]
pub struct CaseError(pub String);

impl std::fmt::Display for CaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(m: impl Into<String>) -> Result<T, CaseError> {
    Err(CaseError(m.into()))
}

impl Sketch {
    pub fn n_vars(&self) -> usize {
        2 * self.point_ids.len() + self.circles.len()
    }
    pub fn radius_var(&self, circle: usize) -> usize {
        2 * self.point_ids.len() + circle
    }

    /// Load a case JSON file.
    pub fn load(path: &str) -> Result<Sketch, CaseError> {
        let txt = std::fs::read_to_string(path).map_err(|e| CaseError(format!("{path}: {e}")))?;
        let v: serde_json::Value =
            serde_json::from_str(&txt).map_err(|e| CaseError(format!("{path}: {e}")))?;
        Self::from_json(&v)
    }

    pub fn from_json(v: &serde_json::Value) -> Result<Sketch, CaseError> {
        let s = |v: &serde_json::Value, k: &str| -> Result<String, CaseError> {
            v.get(k)
                .and_then(|x| x.as_str())
                .map(str::to_string)
                .ok_or_else(|| CaseError(format!("missing string field {k} in {v}")))
        };
        let f = |v: &serde_json::Value, k: &str| -> Result<f64, CaseError> {
            v.get(k)
                .and_then(|x| x.as_f64())
                .ok_or_else(|| CaseError(format!("missing number field {k} in {v}")))
        };
        let name = s(v, "name")?;
        let ents = v
            .get("entities")
            .and_then(|e| e.as_array())
            .ok_or_else(|| CaseError("no entities".into()))?;
        let mut sk = Sketch {
            name,
            point_ids: vec![],
            lines: vec![],
            line_ids: vec![],
            arcs: vec![],
            arc_ids: vec![],
            circles: vec![],
            circle_ids: vec![],
            constraints: vec![],
            x0: vec![],
            reference: None,
            drag: None,
            expected: serde_json::from_value(v.get("expected").cloned().unwrap_or_default())
                .map_err(|e| CaseError(format!("expected: {e}")))?,
        };
        let mut pidx: HashMap<String, usize> = HashMap::new();
        let mut pxy: Vec<(f64, f64)> = vec![];
        let mut radii: Vec<f64> = vec![];
        // points first so lines can reference them regardless of order
        for e in ents {
            if s(e, "type")? == "point" {
                let id = s(e, "id")?;
                pidx.insert(id.clone(), sk.point_ids.len());
                sk.point_ids.push(id);
                pxy.push((f(e, "x")?, f(e, "y")?));
            }
        }
        let gp = |id: &str| -> Result<usize, CaseError> {
            pidx.get(id).copied().ok_or_else(|| CaseError(format!("unknown point {id}")))
        };
        // circle centers are points too; circles listed with their own center point entity
        let mut lidx: HashMap<String, usize> = HashMap::new();
        let mut cidx: HashMap<String, Curve> = HashMap::new();
        for e in ents {
            match s(e, "type")?.as_str() {
                "point" => {}
                "line" => {
                    let id = s(e, "id")?;
                    lidx.insert(id.clone(), sk.lines.len());
                    sk.lines.push(Line { p0: gp(&s(e, "p0")?)?, p1: gp(&s(e, "p1")?)? });
                    sk.line_ids.push(id);
                }
                "arc" => {
                    let id = s(e, "id")?;
                    cidx.insert(id.clone(), Curve::Arc(sk.arcs.len()));
                    sk.arcs.push(Arc {
                        c: gp(&s(e, "center")?)?,
                        s: gp(&s(e, "start")?)?,
                        e: gp(&s(e, "end")?)?,
                    });
                    sk.arc_ids.push(id);
                }
                "circle" => {
                    let id = s(e, "id")?;
                    cidx.insert(id.clone(), Curve::Circle(sk.circles.len()));
                    sk.circles.push(Circle { c: gp(&s(e, "center")?)? });
                    radii.push(f(e, "radius")?);
                    sk.circle_ids.push(id);
                }
                t => return err(format!("unknown entity type {t}")),
            }
        }
        let gl = |id: &str| -> Result<usize, CaseError> {
            lidx.get(id).copied().ok_or_else(|| CaseError(format!("unknown line {id}")))
        };
        let gc = |id: &str| -> Result<Curve, CaseError> {
            cidx.get(id).copied().ok_or_else(|| CaseError(format!("unknown curve {id}")))
        };
        let cons = v
            .get("constraints")
            .and_then(|e| e.as_array())
            .ok_or_else(|| CaseError("no constraints".into()))?;
        for c in cons {
            let id = s(c, "id")?;
            let a = || s(c, "a");
            let b = || s(c, "b");
            let kind = match s(c, "type")?.as_str() {
                "coincident" => Kind::Coincident(gp(&a()?)?, gp(&b()?)?),
                "horizontal" => Kind::Horizontal(gl(&s(c, "line")?)?),
                "vertical" => Kind::Vertical(gl(&s(c, "line")?)?),
                "parallel" => Kind::Parallel(gl(&a()?)?, gl(&b()?)?),
                "perpendicular" => Kind::Perpendicular(gl(&a()?)?, gl(&b()?)?),
                "tangent" => {
                    let (a, b) = (a()?, b()?);
                    match (lidx.get(&a), lidx.get(&b)) {
                        (Some(&l), None) => Kind::TangentLineCurve(l, gc(&b)?),
                        (None, Some(&l)) => Kind::TangentLineCurve(l, gc(&a)?),
                        (None, None) => Kind::TangentCurveCurve(gc(&a)?, gc(&b)?),
                        _ => return err(format!("tangent between two lines: {id}")),
                    }
                }
                "equal" => {
                    let (a, b) = (a()?, b()?);
                    match (lidx.get(&a), lidx.get(&b)) {
                        (Some(&l0), Some(&l1)) => Kind::EqualLines(l0, l1),
                        (None, None) => Kind::EqualCurves(gc(&a)?, gc(&b)?),
                        _ => return err(format!("equal between line and curve: {id}")),
                    }
                }
                "distance" => {
                    let val = f(c, "value")?;
                    let (a, b) = (a()?, b()?);
                    let pa = gp(&a)?;
                    match lidx.get(&b) {
                        Some(&l) => Kind::DistPL(pa, l, val),
                        None => Kind::DistPP(pa, gp(&b)?, val),
                    }
                }
                "radius" => Kind::Radius(gc(&s(c, "curve")?)?, f(c, "value")?),
                "angle" => Kind::Angle(gl(&a()?)?, gl(&b()?)?, f(c, "value")?.to_radians()),
                "fixed" => Kind::Fixed(gp(&s(c, "point")?)?, f(c, "x")?, f(c, "y")?),
                t => return err(format!("unknown constraint type {t}")),
            };
            sk.constraints.push(Constraint { id, kind });
        }
        let np = sk.point_ids.len();
        let mut x0 = vec![0.0; 2 * np + sk.circles.len()];
        for (i, (x, y)) in pxy.iter().enumerate() {
            x0[2 * i] = *x;
            x0[2 * i + 1] = *y;
        }
        for (j, r) in radii.iter().enumerate() {
            x0[2 * np + j] = *r;
        }
        sk.x0 = x0;
        if let Some(r) = v.get("reference").and_then(|r| r.as_object()) {
            let mut xr = vec![f64::NAN; sk.n_vars()];
            for (i, pid) in sk.point_ids.iter().enumerate() {
                if let Some(a) = r.get(pid).and_then(|a| a.as_array()) {
                    xr[2 * i] = a.first().and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
                    xr[2 * i + 1] = a.get(1).and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
                }
            }
            for (j, cid) in sk.circle_ids.iter().enumerate() {
                if let Some(v) = r.get(&format!("{cid}.r")).and_then(|v| v.as_f64()) {
                    xr[2 * np + j] = v;
                }
            }
            sk.reference = Some(xr);
        }
        if let Some(d) = v.get("drag") {
            let path = d
                .get("path")
                .and_then(|p| p.as_array())
                .ok_or_else(|| CaseError("drag.path".into()))?
                .iter()
                .map(|p| {
                    let a = p.as_array();
                    [
                        a.and_then(|a| a.first()).and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
                        a.and_then(|a| a.get(1)).and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
                    ]
                })
                .collect();
            sk.drag = Some(Drag {
                point: gp(&s(d, "point")?)?,
                start_from_solved: s(d, "start_from")? == "solved",
                path,
            });
        }
        Ok(sk)
    }

    // ------------------------------------------------------------------ checker
    fn p(&self, x: &[f64], i: usize) -> (f64, f64) {
        (x[2 * i], x[2 * i + 1])
    }
    fn center_radius(&self, x: &[f64], c: Curve) -> ((f64, f64), f64) {
        match c {
            Curve::Arc(a) => {
                let a = self.arcs[a];
                let c = self.p(x, a.c);
                let s = self.p(x, a.s);
                (c, (s.0 - c.0).hypot(s.1 - c.1))
            }
            Curve::Circle(k) => (self.p(x, self.circles[k].c), x[self.radius_var(k)]),
        }
    }
    fn dir(&self, x: &[f64], l: usize) -> (f64, f64) {
        let a = self.p(x, self.lines[l].p0);
        let b = self.p(x, self.lines[l].p1);
        (b.0 - a.0, b.1 - a.1)
    }
    fn dist_point_line(&self, x: &[f64], p: usize, l: usize) -> f64 {
        self.dist_xy_line(x, self.p(x, p), l)
    }
    fn dist_xy_line(&self, x: &[f64], q: (f64, f64), l: usize) -> f64 {
        let a = self.p(x, self.lines[l].p0);
        let u = self.dir(x, l);
        ((u.0 * (q.1 - a.1) - u.1 * (q.0 - a.0)) / u.0.hypot(u.1)).abs()
    }

    /// Solver-independent residual of each constraint (absolute value; mm or rad), followed by
    /// one entry per arc for its implicit equal-radius equation. NaN propagates.
    pub fn check(&self, x: &[f64]) -> Vec<f64> {
        let mut out = Vec::with_capacity(self.constraints.len() + self.arcs.len());
        for c in &self.constraints {
            let r = match c.kind {
                Kind::Coincident(a, b) => {
                    let (pa, pb) = (self.p(x, a), self.p(x, b));
                    (pa.0 - pb.0).hypot(pa.1 - pb.1)
                }
                Kind::Horizontal(l) => self.dir(x, l).1.abs(),
                Kind::Vertical(l) => self.dir(x, l).0.abs(),
                Kind::Parallel(a, b) => {
                    let (u, v) = (self.dir(x, a), self.dir(x, b));
                    ((u.0 * v.1 - u.1 * v.0) / (u.0.hypot(u.1) * v.0.hypot(v.1))).abs()
                }
                Kind::Perpendicular(a, b) => {
                    let (u, v) = (self.dir(x, a), self.dir(x, b));
                    ((u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1))).abs()
                }
                Kind::TangentLineCurve(l, cu) => {
                    let (c, r) = self.center_radius(x, cu);
                    (self.dist_xy_line(x, c, l) - r).abs()
                }
                Kind::TangentCurveCurve(a, b) => {
                    let ((ca, ra), (cb, rb)) = (self.center_radius(x, a), self.center_radius(x, b));
                    let d = (ca.0 - cb.0).hypot(ca.1 - cb.1);
                    (d - (ra + rb)).abs().min((d - (ra - rb).abs()).abs())
                }
                Kind::EqualLines(a, b) => {
                    let (u, v) = (self.dir(x, a), self.dir(x, b));
                    (u.0.hypot(u.1) - v.0.hypot(v.1)).abs()
                }
                Kind::EqualCurves(a, b) => {
                    (self.center_radius(x, a).1 - self.center_radius(x, b).1).abs()
                }
                Kind::DistPP(a, b, v) => {
                    let (pa, pb) = (self.p(x, a), self.p(x, b));
                    ((pa.0 - pb.0).hypot(pa.1 - pb.1) - v).abs()
                }
                Kind::DistPL(p, l, v) => (self.dist_point_line(x, p, l) - v).abs(),
                Kind::Radius(cu, v) => (self.center_radius(x, cu).1 - v).abs(),
                Kind::Angle(a, b, th) => {
                    let (u, v) = (self.dir(x, a), self.dir(x, b));
                    let ang = (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1);
                    wrap_pi(ang - th).abs()
                }
                Kind::Fixed(p, fx, fy) => {
                    let q = self.p(x, p);
                    (q.0 - fx).hypot(q.1 - fy)
                }
            };
            out.push(r);
        }
        for a in &self.arcs {
            let (c, s, e) = (self.p(x, a.c), self.p(x, a.s), self.p(x, a.e));
            out.push(((s.0 - c.0).hypot(s.1 - c.1) - (e.0 - c.0).hypot(e.1 - c.1)).abs());
        }
        out
    }

    /// Max residual from [`Sketch::check`]; returns +inf if anything is NaN.
    pub fn max_residual(&self, x: &[f64]) -> f64 {
        let mut m = 0.0f64;
        for r in self.check(x) {
            if r.is_nan() {
                return f64::INFINITY;
            }
            m = m.max(r);
        }
        if x.iter().any(|v| !v.is_finite()) {
            return f64::INFINITY;
        }
        m
    }

    /// Points that are joined to `p` by coincident constraints (including `p`).
    pub fn coincident_group(&self, p: usize) -> Vec<usize> {
        let n = self.point_ids.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(p: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while p[r] != r {
                r = p[r];
            }
            r
        }
        for c in &self.constraints {
            if let Kind::Coincident(a, b) = c.kind {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                parent[ra] = rb;
            }
        }
        let root = find(&mut parent, p);
        (0..n).filter(|&i| find(&mut parent, i) == root).collect()
    }

    pub fn constraint_index(&self, id: &str) -> Option<usize> {
        self.constraints.iter().position(|c| c.id == id)
    }
}

/// Wrap an angle to (-pi, pi].
pub fn wrap_pi(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    let mut a = a % t;
    if a > std::f64::consts::PI {
        a -= t;
    } else if a <= -std::f64::consts::PI {
        a += t;
    }
    a
}

/// Max movement (mm) of any point not in `exclude` between two canonical states.
pub fn max_jump(sk: &Sketch, prev: &[f64], cur: &[f64], exclude: &[usize]) -> f64 {
    let mut m = 0.0f64;
    for i in 0..sk.point_ids.len() {
        if exclude.contains(&i) {
            continue;
        }
        let d = (cur[2 * i] - prev[2 * i]).hypot(cur[2 * i + 1] - prev[2 * i + 1]);
        m = m.max(if d.is_nan() { f64::INFINITY } else { d });
    }
    m
}

/// Max abs difference to the reference solution over the variables the reference defines.
pub fn ref_error(reference: &[f64], x: &[f64]) -> f64 {
    reference
        .iter()
        .zip(x)
        .filter(|(r, _)| r.is_finite())
        .map(|(r, v)| (r - v).abs())
        .fold(0.0, |m, d| if d.is_nan() { f64::INFINITY } else { m.max(d) })
}

/// Deterministic splitmix64 RNG (no dependency), uniform in [-1, 1).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// Perturb the initial guess: every point coordinate by U(-amp, amp) mm, radii by U(-amp/2, amp/2)
/// (clamped to stay >= 0.5 mm). Identical for every solver given the same seed.
pub fn perturb(sk: &Sketch, x: &[f64], amp: f64, seed: u64) -> Vec<f64> {
    let mut rng = Rng::new(seed);
    let mut y = x.to_vec();
    let np = sk.point_ids.len();
    for v in y.iter_mut().take(2 * np) {
        *v += amp * rng.uniform();
    }
    for v in y.iter_mut().skip(2 * np) {
        *v = (*v + 0.5 * amp * rng.uniform()).max(0.5);
    }
    y
}

/// Timing summary (nearest-rank percentiles).
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Stats {
    pub n: usize,
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
    pub mean: f64,
}

impl Stats {
    pub fn of(v: &[f64]) -> Stats {
        let mut s = v.to_vec();
        s.sort_by(|a, b| a.total_cmp(b));
        let n = s.len();
        if n == 0 {
            return Stats { n, p50: f64::NAN, p95: f64::NAN, max: f64::NAN, mean: f64::NAN };
        }
        let rank = |p: f64| s[((p * n as f64).ceil() as usize).clamp(1, n) - 1];
        Stats { n, p50: rank(0.50), p95: rank(0.95), max: s[n - 1], mean: s.iter().sum::<f64>() / n as f64 }
    }
}

/// Path to the shared cases directory (relative to a spike crate's manifest dir).
pub fn case_path(manifest_dir: &str, name: &str) -> String {
    format!("{manifest_dir}/../cases/{name}.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(n: &str) -> Sketch {
        Sketch::load(&case_path(env!("CARGO_MANIFEST_DIR"), n)).unwrap()
    }

    #[test]
    fn reference_geometry_satisfies_every_constraint() {
        // The exact design geometry must pass the checker; otherwise the checker or the case is wrong.
        for n in ["S1", "S2"] {
            let sk = load(n);
            let r = sk.reference.clone().unwrap();
            let res = sk.check(&r);
            let mut checked = 0;
            for (i, v) in res.iter().enumerate() {
                if v.is_nan() {
                    continue; // S2 slot: free position, not in the reference
                }
                checked += 1;
                assert!(*v < 1e-12, "{n}: residual {i} = {v}");
            }
            assert!(checked >= 25, "{n}: only {checked} residuals checked");
        }
    }

    #[test]
    fn checker_detects_violation() {
        let sk = load("S1");
        let mut r = sk.reference.clone().unwrap();
        r[0] += 0.1; // move L1.p0
        assert!(sk.max_residual(&r) > 0.05);
        r[0] = f64::NAN;
        assert_eq!(sk.max_residual(&r), f64::INFINITY);
    }

    #[test]
    fn stats_percentiles() {
        let v: Vec<f64> = (1..=100).map(|i| i as f64).collect();
        let s = Stats::of(&v);
        assert_eq!(s.p50, 50.0);
        assert_eq!(s.p95, 95.0);
        assert_eq!(s.max, 100.0);
    }

    #[test]
    fn wrap_pi_range() {
        assert!((wrap_pi(3.0 * std::f64::consts::PI) - std::f64::consts::PI).abs() < 1e-12);
        assert!((wrap_pi(-0.5) + 0.5).abs() < 1e-15);
    }

    #[test]
    fn coincident_group_s3() {
        let sk = load("S3");
        let p = sk.drag.as_ref().unwrap().point;
        // crank.p1, coupler.p0, tri1.p0
        assert_eq!(sk.coincident_group(p).len(), 3);
    }
}
