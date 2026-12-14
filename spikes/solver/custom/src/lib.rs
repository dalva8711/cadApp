//! Custom 2D sketch constraint solver (spike, task 1.15).
//!
//! - **Solve:** Levenberg-Marquardt (Nielsen damping update) on the residual vector F(x) with an
//!   **analytic Jacobian**, dense normal equations solved by Cholesky. Damping matrix is
//!   `lambda * (diag(JtJ) + I)` with `lambda >= 1e-7`, which keeps steps minimum-norm-like in the
//!   null space of under-constrained sketches (important for drag stability).
//! - **DOF:** `n_free_vars - rank(J)` via SVD at the solved point (relative tolerance 1e-8).
//! - **Redundant / conflicting:** constraints are processed in the order the user added them; a
//!   constraint whose (normalised) Jacobian rows add no new direction to the rows before it
//!   (modified Gram-Schmidt, relative tolerance 1e-6) is *dependent*. The independent subset is
//!   solved; a dependent constraint is **redundant** if it is then satisfied (|r| < 1e-8) and
//!   **conflicting** otherwise. Repeated (max 3x) at the new point because dependency is only exact
//!   on the constraint manifold.
//! - **Drag:** at mouse-down, rank test: if removing the dragged point's two columns leaves
//!   rank(J) unchanged, the point is free in 2 DOF and each step **temporarily fixes** it at the
//!   target. Otherwise each step **projects**: warm start from the previous solution with the point
//!   moved to the target, and solve without fixing it.
//!
//! Tolerances are absolute residuals in mm (lengths) or rad (angles); internal convergence target
//! is max |F| < 1e-11. Nothing here panics on bad geometry: NaN/inf residuals make the solve
//! return `converged = false` with the last finite state.

use nalgebra::{Cholesky, DMatrix, DVector};
use solver_common::{wrap_pi, Curve, Kind, Sketch};

/// A radius: either a variable (circle) or |start - center| (arc).
#[derive(Clone, Copy, Debug)]
enum Rad {
    Var(usize),
    Pts(usize, usize),
}

type L = (usize, usize); // line as (p0, p1) point indices

#[derive(Clone, Copy, Debug)]
enum Eq {
    /// x[a] - x[b] - v, or x[a] - v when b is None
    Lin { a: usize, b: Option<usize>, v: f64 },
    Parallel { l0: L, l1: L },
    Perp { l0: L, l1: L },
    Angle { l0: L, l1: L, th: f64 },
    /// signed distance(center, line) - sigma * r
    TanLine { l: L, c: usize, r: Rad, sigma: f64 },
    /// |c0-c1| - (r0 + r1) (external) or |c0-c1| - sigma (r0 - r1) (internal)
    TanCC { c0: usize, r0: Rad, c1: usize, r1: Rad, internal: bool, sigma: f64 },
    EqLen { l0: L, l1: L },
    EqRad { r0: Rad, r1: Rad },
    DistPP { p: usize, q: usize, v: f64 },
    DistPL { p: usize, l: L, v: f64, sigma: f64 },
    RadVal { r: Rad, v: f64 },
    ArcEq { c: usize, s: usize, e: usize },
    /// w * (x[a] - v): soft drag target (only used transiently while dragging)
    Soft { a: usize, v: f64, w: f64 },
}

const TINY: f64 = 1e-12;

#[inline]
fn pt(x: &[f64], p: usize) -> (f64, f64) {
    (x[2 * p], x[2 * p + 1])
}
#[inline]
fn push(g: &mut Vec<(usize, f64)>, p: usize, d: (f64, f64)) {
    g.push((2 * p, d.0));
    g.push((2 * p + 1, d.1));
}
#[inline]
fn sub(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}
#[inline]
fn neg(a: (f64, f64)) -> (f64, f64) {
    (-a.0, -a.1)
}
#[inline]
fn norm(a: (f64, f64)) -> f64 {
    a.0.hypot(a.1).max(TINY)
}

fn rad_val(x: &[f64], r: Rad, k: f64, g: &mut Vec<(usize, f64)>) -> f64 {
    match r {
        Rad::Var(i) => {
            g.push((i, k));
            x[i]
        }
        Rad::Pts(c, s) => {
            let d = sub(pt(x, s), pt(x, c));
            let n = norm(d);
            push(g, s, (k * d.0 / n, k * d.1 / n));
            push(g, c, (-k * d.0 / n, -k * d.1 / n));
            n
        }
    }
}

/// Signed distance from point w0 to line l (left of p0->p1 positive), with gradients scaled by k.
fn signed_dist(x: &[f64], q: usize, l: L, k: f64, g: &mut Vec<(usize, f64)>) -> f64 {
    let p0 = pt(x, l.0);
    let u = sub(pt(x, l.1), p0);
    let w = sub(pt(x, q), p0);
    let a = norm(u);
    let n = u.0 * w.1 - u.1 * w.0;
    let du = (w.1 / a - n * u.0 / (a * a * a), -w.0 / a - n * u.1 / (a * a * a));
    let dw = (-u.1 / a, u.0 / a);
    push(g, l.1, (k * du.0, k * du.1));
    push(g, q, (k * dw.0, k * dw.1));
    push(g, l.0, (-k * (du.0 + dw.0), -k * (du.1 + dw.1)));
    n / a
}

impl Eq {
    /// Residual value; appends (var, dF/dvar) pairs to `g` (duplicates are summed by the caller).
    fn eval(&self, x: &[f64], g: &mut Vec<(usize, f64)>) -> f64 {
        match *self {
            Eq::Lin { a, b, v } => {
                g.push((a, 1.0));
                match b {
                    Some(b) => {
                        g.push((b, -1.0));
                        x[a] - x[b] - v
                    }
                    None => x[a] - v,
                }
            }
            Eq::Parallel { l0, l1 } | Eq::Perp { l0, l1 } => {
                let u = sub(pt(x, l0.1), pt(x, l0.0));
                let v = sub(pt(x, l1.1), pt(x, l1.0));
                let (a, b) = (norm(u), norm(v));
                let ab = a * b;
                let (f, du, dv) = if matches!(self, Eq::Parallel { .. }) {
                    let c = u.0 * v.1 - u.1 * v.0;
                    (
                        c / ab,
                        (v.1 / ab - c * u.0 / (a * a * ab), -v.0 / ab - c * u.1 / (a * a * ab)),
                        (-u.1 / ab - c * v.0 / (b * b * ab), u.0 / ab - c * v.1 / (b * b * ab)),
                    )
                } else {
                    let d = u.0 * v.0 + u.1 * v.1;
                    (
                        d / ab,
                        (v.0 / ab - d * u.0 / (a * a * ab), v.1 / ab - d * u.1 / (a * a * ab)),
                        (u.0 / ab - d * v.0 / (b * b * ab), u.1 / ab - d * v.1 / (b * b * ab)),
                    )
                };
                push(g, l0.1, du);
                push(g, l0.0, neg(du));
                push(g, l1.1, dv);
                push(g, l1.0, neg(dv));
                f
            }
            Eq::Angle { l0, l1, th } => {
                let u = sub(pt(x, l0.1), pt(x, l0.0));
                let v = sub(pt(x, l1.1), pt(x, l1.0));
                let c = u.0 * v.1 - u.1 * v.0;
                let d = u.0 * v.0 + u.1 * v.1;
                let den = (c * c + d * d).max(TINY);
                let du = ((d * v.1 - c * v.0) / den, (-d * v.0 - c * v.1) / den);
                let dv = ((-d * u.1 - c * u.0) / den, (d * u.0 - c * u.1) / den);
                push(g, l0.1, du);
                push(g, l0.0, neg(du));
                push(g, l1.1, dv);
                push(g, l1.0, neg(dv));
                wrap_pi(c.atan2(d) - th)
            }
            Eq::TanLine { l, c, r, sigma } => {
                let s = signed_dist(x, c, l, 1.0, g);
                s - sigma * rad_val(x, r, -sigma, g)
            }
            Eq::TanCC { c0, r0, c1, r1, internal, sigma } => {
                let d = sub(pt(x, c0), pt(x, c1));
                let n = norm(d);
                push(g, c0, (d.0 / n, d.1 / n));
                push(g, c1, (-d.0 / n, -d.1 / n));
                if internal {
                    n - sigma * (rad_val(x, r0, -sigma, g) - rad_val(x, r1, sigma, g))
                } else {
                    n - rad_val(x, r0, -1.0, g) - rad_val(x, r1, -1.0, g)
                }
            }
            Eq::EqLen { l0, l1 } => {
                let u = sub(pt(x, l0.1), pt(x, l0.0));
                let v = sub(pt(x, l1.1), pt(x, l1.0));
                let (a, b) = (norm(u), norm(v));
                push(g, l0.1, (u.0 / a, u.1 / a));
                push(g, l0.0, (-u.0 / a, -u.1 / a));
                push(g, l1.1, (-v.0 / b, -v.1 / b));
                push(g, l1.0, (v.0 / b, v.1 / b));
                a - b
            }
            Eq::EqRad { r0, r1 } => rad_val(x, r0, 1.0, g) - rad_val(x, r1, -1.0, g),
            Eq::DistPP { p, q, v } => {
                let d = sub(pt(x, p), pt(x, q));
                let n = norm(d);
                push(g, p, (d.0 / n, d.1 / n));
                push(g, q, (-d.0 / n, -d.1 / n));
                n - v
            }
            Eq::DistPL { p, l, v, sigma } => signed_dist(x, p, l, 1.0, g) - sigma * v,
            Eq::RadVal { r, v } => rad_val(x, r, 1.0, g) - v,
            Eq::ArcEq { c, s, e } => rad_val(x, Rad::Pts(c, s), 1.0, g) - rad_val(x, Rad::Pts(c, e), -1.0, g),
            Eq::Soft { a, v, w } => {
                g.push((a, w));
                w * (x[a] - v)
            }
        }
    }
}

/// The compiled equation system for one sketch.
pub struct System {
    n: usize,
    eqs: Vec<Eq>,
    /// owner[i] = constraint index for eq i, or n_constraints + arc index for implicit arc eqs.
    owner: Vec<usize>,
    n_constraints: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Info {
    pub converged: bool,
    pub iterations: usize,
    pub max_residual: f64,
}

#[derive(Debug, Clone)]
pub struct Diagnostics {
    pub dof: i64,
    pub rank: usize,
    pub redundant: Vec<usize>,
    pub conflicting: Vec<usize>,
    /// For each dependent constraint, the constraints its rows are a combination of.
    pub groups: Vec<(usize, Vec<usize>)>,
    /// Final state used for classification (independent subset solved).
    pub x: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragMode {
    Fix,
    Project,
}

pub const TOL: f64 = 1e-11;
pub const MAX_ITER: usize = 100;

fn line(sk: &Sketch, l: usize) -> L {
    (sk.lines[l].p0, sk.lines[l].p1)
}
fn curve(sk: &Sketch, c: Curve) -> (usize, Rad) {
    match c {
        Curve::Arc(a) => (sk.arcs[a].c, Rad::Pts(sk.arcs[a].c, sk.arcs[a].s)),
        Curve::Circle(k) => (sk.circles[k].c, Rad::Var(sk.radius_var(k))),
    }
}
/// If line `l` and arc `cu` share an endpoint through coincident constraints, the arc's endpoint.
pub fn shared_endpoint(sk: &Sketch, l: L, cu: Curve) -> Option<usize> {
    let Curve::Arc(a) = cu else { return None };
    let a = sk.arcs[a];
    for p in [l.0, l.1] {
        let g = sk.coincident_group(p);
        for d in [a.s, a.e] {
            if g.contains(&d) {
                return Some(d);
            }
        }
    }
    None
}

fn sgn(v: f64) -> f64 {
    if v < 0.0 {
        -1.0
    } else {
        1.0
    }
}

impl System {
    /// Compile a sketch. Orientation choices (tangent side, signed distances, internal/external
    /// tangency) are taken from `x0`, i.e. from how the user drew it.
    pub fn new(sk: &Sketch, x0: &[f64]) -> System {
        Self::new_with(sk, x0, true)
    }

    /// `endpoint_tangent`: when a tangent line and arc share a (coincident) endpoint D, use
    /// `line ⟂ (D - center)` instead of `dist(center, line) = r`. The distance form has a double
    /// root at the tangent point (J loses rank exactly at the solution), which makes convergence
    /// linear and the DOF count wrong; the endpoint form is well-conditioned.
    pub fn new_with(sk: &Sketch, x0: &[f64], endpoint_tangent: bool) -> System {
        let mut eqs = vec![];
        let mut owner = vec![];
        let nc = sk.constraints.len();
        let mut scratch = vec![];
        for (ci, c) in sk.constraints.iter().enumerate() {
            let mut add = |e: Eq| {
                eqs.push(e);
                owner.push(ci);
            };
            match c.kind {
                Kind::Coincident(a, b) => {
                    add(Eq::Lin { a: 2 * a, b: Some(2 * b), v: 0.0 });
                    add(Eq::Lin { a: 2 * a + 1, b: Some(2 * b + 1), v: 0.0 });
                }
                Kind::Horizontal(l) => {
                    let (p0, p1) = line(sk, l);
                    add(Eq::Lin { a: 2 * p1 + 1, b: Some(2 * p0 + 1), v: 0.0 });
                }
                Kind::Vertical(l) => {
                    let (p0, p1) = line(sk, l);
                    add(Eq::Lin { a: 2 * p1, b: Some(2 * p0), v: 0.0 });
                }
                Kind::Parallel(a, b) => add(Eq::Parallel { l0: line(sk, a), l1: line(sk, b) }),
                Kind::Perpendicular(a, b) => add(Eq::Perp { l0: line(sk, a), l1: line(sk, b) }),
                Kind::Angle(a, b, th) => add(Eq::Angle { l0: line(sk, a), l1: line(sk, b), th }),
                Kind::TangentLineCurve(l, cu) => {
                    let (c, r) = curve(sk, cu);
                    let l = line(sk, l);
                    if let (true, Some(d)) = (endpoint_tangent, shared_endpoint(sk, l, cu)) {
                        add(Eq::Perp { l0: l, l1: (c, d) });
                        continue;
                    }
                    scratch.clear();
                    let s = signed_dist(x0, c, l, 1.0, &mut scratch);
                    add(Eq::TanLine { l, c, r, sigma: sgn(s) });
                }
                Kind::TangentCurveCurve(a, b) => {
                    let ((c0, r0), (c1, r1)) = (curve(sk, a), curve(sk, b));
                    scratch.clear();
                    let d = norm(sub(pt(x0, c0), pt(x0, c1)));
                    let rv0 = rad_val(x0, r0, 1.0, &mut scratch);
                    let rv1 = rad_val(x0, r1, 1.0, &mut scratch);
                    let internal = (d - (rv0 - rv1).abs()).abs() < (d - (rv0 + rv1)).abs();
                    add(Eq::TanCC { c0, r0, c1, r1, internal, sigma: sgn(rv0 - rv1) });
                }
                Kind::EqualLines(a, b) => add(Eq::EqLen { l0: line(sk, a), l1: line(sk, b) }),
                Kind::EqualCurves(a, b) => add(Eq::EqRad { r0: curve(sk, a).1, r1: curve(sk, b).1 }),
                Kind::DistPP(p, q, v) => add(Eq::DistPP { p, q, v }),
                Kind::DistPL(p, l, v) => {
                    let l = line(sk, l);
                    scratch.clear();
                    let s = signed_dist(x0, p, l, 1.0, &mut scratch);
                    add(Eq::DistPL { p, l, v, sigma: sgn(s) });
                }
                Kind::Radius(cu, v) => add(Eq::RadVal { r: curve(sk, cu).1, v }),
                Kind::Fixed(p, fx, fy) => {
                    add(Eq::Lin { a: 2 * p, b: None, v: fx });
                    add(Eq::Lin { a: 2 * p + 1, b: None, v: fy });
                }
            }
        }
        for (ai, a) in sk.arcs.iter().enumerate() {
            eqs.push(Eq::ArcEq { c: a.c, s: a.s, e: a.e });
            owner.push(nc + ai);
        }
        System { n: sk.n_vars(), eqs, owner, n_constraints: nc }
    }

    pub fn n_vars(&self) -> usize {
        self.n
    }
    pub fn n_eqs(&self) -> usize {
        self.eqs.len()
    }

    /// Residuals of active equations, and (optionally) the dense Jacobian over the given columns.
    fn eval(
        &self,
        x: &[f64],
        active: &[bool],
        col: &[Option<usize>],
        ncols: usize,
        want_j: bool,
    ) -> (DVector<f64>, DMatrix<f64>) {
        let rows: Vec<usize> = (0..self.eqs.len()).filter(|&i| active[i]).collect();
        let mut f = DVector::zeros(rows.len());
        let mut j = DMatrix::zeros(if want_j { rows.len() } else { 0 }, if want_j { ncols } else { 0 });
        let mut g = Vec::with_capacity(16);
        for (r, &i) in rows.iter().enumerate() {
            g.clear();
            f[r] = self.eqs[i].eval(x, &mut g);
            if want_j {
                for &(v, d) in &g {
                    if let Some(c) = col[v] {
                        j[(r, c)] += d;
                    }
                }
            }
        }
        (f, j)
    }

    fn columns(&self, fixed: &[bool]) -> (Vec<Option<usize>>, Vec<usize>) {
        let mut col = vec![None; self.n];
        let mut vars = vec![];
        for v in 0..self.n {
            if !fixed[v] {
                col[v] = Some(vars.len());
                vars.push(v);
            }
        }
        (col, vars)
    }

    /// Solve all equations; variables with `fixed[v]` are held constant.
    pub fn solve(&self, x: &mut [f64], fixed: &[bool]) -> Info {
        self.solve_masked(x, fixed, &vec![true; self.eqs.len()])
    }

    /// Levenberg-Marquardt on the active equations only.
    pub fn solve_masked(&self, x: &mut [f64], fixed: &[bool], active: &[bool]) -> Info {
        self.lm(x, fixed, active, 1e-3, false)
    }

    /// LM core. `lambda0`: initial damping (1e-6 for warm-started drag steps). `least_squares`:
    /// the system may be inconsistent (soft targets), so also stop when steps become negligible.
    fn lm(&self, x: &mut [f64], fixed: &[bool], active: &[bool], lambda0: f64, least_squares: bool) -> Info {
        let (col, vars) = self.columns(fixed);
        let nf = vars.len();
        let (mut f, mut j) = self.eval(x, active, &col, nf, true);
        let mut lambda = lambda0.max(1e-7);
        let mut nu = 2.0;
        let mut xn = x.to_vec();
        for it in 0..MAX_ITER {
            let fmax = f.amax();
            if !fmax.is_finite() {
                return Info { converged: false, iterations: it, max_residual: f64::INFINITY };
            }
            if fmax < TOL || nf == 0 {
                return Info { converged: fmax < TOL, iterations: it, max_residual: fmax };
            }
            let a = j.transpose() * &j;
            let g = j.transpose() * &f;
            let cost = f.norm_squared();
            loop {
                let mut m = a.clone();
                for i in 0..nf {
                    m[(i, i)] += lambda * (a[(i, i)] + 1.0);
                }
                let step = Cholesky::new(m).map(|ch| -ch.solve(&g));
                let Some(delta) = step else {
                    lambda *= nu;
                    nu *= 2.0;
                    if lambda > 1e16 {
                        return Info { converged: false, iterations: it, max_residual: fmax };
                    }
                    continue;
                };
                for (k, &v) in vars.iter().enumerate() {
                    xn[v] = x[v] + delta[k];
                }
                let (fnew, _) = self.eval(&xn, active, &col, nf, false);
                let cost_new = fnew.norm_squared();
                let mut dd = DVector::zeros(nf);
                for i in 0..nf {
                    dd[i] = lambda * (a[(i, i)] + 1.0) * delta[i];
                }
                let pred = delta.dot(&(dd - &g));
                if cost_new.is_finite() && cost_new < cost {
                    let rho = if pred > 0.0 { (cost - cost_new) / pred } else { 1.0 };
                    lambda = (lambda * (1.0f64 / 3.0).max(1.0 - (2.0 * rho - 1.0).powi(3))).max(1e-7);
                    nu = 2.0;
                    x.copy_from_slice(&xn);
                    if least_squares && delta.amax() < 1e-10 {
                        let (f2, _) = self.eval(x, active, &col, nf, false);
                        return Info { converged: true, iterations: it + 1, max_residual: f2.amax() };
                    }
                    break;
                }
                lambda *= nu;
                nu *= 2.0;
                xn.copy_from_slice(x);
                if lambda > 1e16 {
                    return Info { converged: false, iterations: it, max_residual: fmax };
                }
            }
            let (f2, j2) = self.eval(x, active, &col, nf, true);
            f = f2;
            j = j2;
        }
        let fmax = f.amax();
        Info { converged: fmax < TOL, iterations: MAX_ITER, max_residual: fmax }
    }

    /// Full Jacobian (all equations, all non-fixed variables).
    fn jacobian(&self, x: &[f64], fixed: &[bool]) -> DMatrix<f64> {
        let (col, vars) = self.columns(fixed);
        self.eval(x, &vec![true; self.eqs.len()], &col, vars.len(), true).1
    }

    fn rank(j: &DMatrix<f64>) -> usize {
        if j.nrows() == 0 || j.ncols() == 0 {
            return 0;
        }
        let sv = j.clone().svd(false, false).singular_values;
        let smax = sv.max().max(1.0);
        sv.iter().filter(|&&s| s > 1e-8 * smax).count()
    }

    /// DOF = free variables - rank(J) at `x`.
    pub fn dof(&self, x: &[f64]) -> (i64, usize) {
        let j = self.jacobian(x, &vec![false; self.n]);
        let r = Self::rank(&j);
        (self.n as i64 - r as i64, r)
    }

    /// Constraints whose rows are linearly dependent on earlier rows (in user order).
    fn dependent(&self, x: &[f64]) -> (Vec<bool>, Vec<(usize, Vec<usize>)>) {
        let j = self.jacobian(x, &vec![false; self.n]);
        // implicit arc equations are entity-level: process them first
        let mut order: Vec<usize> = (0..self.eqs.len()).filter(|&i| self.owner[i] >= self.n_constraints).collect();
        order.extend((0..self.eqs.len()).filter(|&i| self.owner[i] < self.n_constraints));
        let mut basis: Vec<DVector<f64>> = vec![];
        let mut indep_rows: Vec<usize> = vec![];
        let mut dep = vec![false; self.n_constraints];
        let mut dep_rows: Vec<usize> = vec![];
        for &i in &order {
            let r = j.row(i).transpose();
            let nr = r.norm();
            if nr < 1e-14 {
                if self.owner[i] < self.n_constraints {
                    dep[self.owner[i]] = true;
                    dep_rows.push(i);
                }
                continue;
            }
            let mut v = r / nr;
            for _ in 0..2 {
                for b in &basis {
                    let p = b.dot(&v);
                    v -= b * p;
                }
            }
            let res = v.norm();
            if res < 1e-6 {
                if self.owner[i] < self.n_constraints {
                    dep[self.owner[i]] = true;
                }
                dep_rows.push(i);
            } else {
                basis.push(v / res);
                indep_rows.push(i);
            }
        }
        // dependency groups: express each dependent row in terms of the independent rows
        let mut groups = vec![];
        if !indep_rows.is_empty() {
            let mut b = DMatrix::zeros(self.n, indep_rows.len());
            for (k, &i) in indep_rows.iter().enumerate() {
                b.set_column(k, &j.row(i).transpose());
            }
            let svd = b.svd(true, true);
            for &i in &dep_rows {
                let r = j.row(i).transpose();
                if let Ok(c) = svd.solve(&r, 1e-10) {
                    let mut g: Vec<usize> = indep_rows
                        .iter()
                        .zip(c.iter())
                        .filter(|(_, c)| c.abs() > 1e-6)
                        .map(|(&row, _)| self.owner[row])
                        .collect();
                    g.sort();
                    g.dedup();
                    groups.push((self.owner[i], g));
                }
            }
        }
        (dep, groups)
    }

    /// Full diagnosis: DOF, redundant and conflicting constraints (see module docs).
    pub fn diagnose(&self, x0: &[f64]) -> Diagnostics {
        let free = vec![false; self.n];
        let mut x = x0.to_vec();
        self.solve(&mut x, &free);
        let mut dep = vec![false; self.n_constraints];
        let mut groups = vec![];
        for _ in 0..3 {
            let (d, g) = self.dependent(&x);
            let changed = d != dep;
            dep = d;
            groups = g;
            let active: Vec<bool> = self.owner.iter().map(|&o| o >= self.n_constraints || !dep[o]).collect();
            self.solve_masked(&mut x, &free, &active);
            if !changed {
                break;
            }
        }
        let all = vec![true; self.eqs.len()];
        let (col, vars) = self.columns(&free);
        let (f, _) = self.eval(&x, &all, &col, vars.len(), false);
        let mut worst = vec![0.0f64; self.n_constraints];
        for (i, &o) in self.owner.iter().enumerate() {
            if o < self.n_constraints {
                worst[o] = worst[o].max(f[i].abs());
            }
        }
        let mut redundant = vec![];
        let mut conflicting = vec![];
        for c in 0..self.n_constraints {
            if dep[c] {
                if worst[c] < 1e-8 {
                    redundant.push(c);
                } else {
                    conflicting.push(c);
                }
            }
        }
        let (dof, rank) = self.dof(&x);
        Diagnostics { dof, rank, redundant, conflicting, groups, x }
    }

    /// Decide how to drag `point` (once, at mouse-down).
    pub fn drag_mode(&self, x: &[f64], point: usize) -> DragMode {
        let j = self.jacobian(x, &vec![false; self.n]);
        let mut fixed = vec![false; self.n];
        fixed[2 * point] = true;
        fixed[2 * point + 1] = true;
        let jr = self.jacobian(x, &fixed);
        if Self::rank(&jr) == Self::rank(&j) {
            DragMode::Fix
        } else {
            DragMode::Project
        }
    }

    /// One drag step, warm-started from `x_prev`. Returns the new state and solve info.
    pub fn drag_step(&self, x_prev: &[f64], point: usize, target: [f64; 2], mode: DragMode) -> (Vec<f64>, Info) {
        let free = vec![false; self.n];
        let all = vec![true; self.eqs.len()];
        if mode == DragMode::Fix {
            let mut x = x_prev.to_vec();
            x[2 * point] = target[0];
            x[2 * point + 1] = target[1];
            let mut fixed = free.clone();
            fixed[2 * point] = true;
            fixed[2 * point + 1] = true;
            let info = self.lm(&mut x, &fixed, &all, 1e-6, false);
            if info.converged {
                return (x, info);
            }
        }
        // Project: minimise |F_hard|^2 + w^2 |p - target|^2 (w = 1e-2) from the previous state,
        // then polish the hard constraints alone. Converges to the locally closest reachable
        // position without teleporting the rest of the sketch.
        let mut x = x_prev.to_vec();
        let w = 1e-2;
        let mut soft = System { n: self.n, eqs: self.eqs.clone(), owner: self.owner.clone(), n_constraints: self.n_constraints };
        soft.eqs.push(Eq::Soft { a: 2 * point, v: target[0], w });
        soft.eqs.push(Eq::Soft { a: 2 * point + 1, v: target[1], w });
        soft.owner.push(usize::MAX);
        soft.owner.push(usize::MAX);
        let i1 = soft.lm(&mut x, &free, &vec![true; soft.eqs.len()], 1e-6, true);
        let mut info = self.lm(&mut x, &free, &all, 1e-6, false);
        info.iterations += i1.iterations;
        (x, info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solver_common::{case_path, perturb};

    fn load(n: &str) -> Sketch {
        Sketch::load(&case_path(env!("CARGO_MANIFEST_DIR"), n)).unwrap()
    }

    fn sketch(json: &str) -> Sketch {
        Sketch::from_json(&serde_json::from_str(json).unwrap()).unwrap()
    }

    /// Analytic Jacobian vs central differences for every equation in every case.
    #[test]
    fn jacobian_matches_finite_differences() {
        for n in ["S1", "S2", "S3", "S4", "S5", "TANCC"] {
            let sk = if n == "TANCC" { tangent_circles() } else { load(n) };
            let x = perturb(&sk, &sk.x0, 0.3, 99);
            let sys = System::new(&sk, &x);
            let j = sys.jacobian(&x, &vec![false; sys.n]);
            let h = 1e-6;
            for v in 0..sys.n {
                let mut xp = x.clone();
                let mut xm = x.clone();
                xp[v] += h;
                xm[v] -= h;
                let all = vec![true; sys.eqs.len()];
                let col: Vec<Option<usize>> = (0..sys.n).map(Some).collect();
                let (fp, _) = sys.eval(&xp, &all, &col, sys.n, false);
                let (fm, _) = sys.eval(&xm, &all, &col, sys.n, false);
                for r in 0..sys.eqs.len() {
                    let fd = (fp[r] - fm[r]) / (2.0 * h);
                    assert!((fd - j[(r, v)]).abs() < 1e-6 * (1.0 + fd.abs()), "{n} eq {r} {:?} var {v}: fd {fd} an {}", sys.eqs[r], j[(r, v)]);
                }
            }
        }
    }

    fn tangent_circles() -> Sketch {
        sketch(r#"{"name":"TANCC","expected":{"dof":0,"redundant":[],"conflicting":[]},
          "entities":[{"id":"a.c","type":"point","x":0,"y":0},{"id":"b.c","type":"point","x":9,"y":1},
                      {"id":"i.c","type":"point","x":1,"y":0.5},
                      {"id":"a","type":"circle","center":"a.c","radius":5},{"id":"b","type":"circle","center":"b.c","radius":3},
                      {"id":"i","type":"circle","center":"i.c","radius":2}],
          "constraints":[{"id":"f","type":"fixed","point":"a.c","x":0,"y":0},{"id":"ra","type":"radius","curve":"a","value":5},
                         {"id":"rb","type":"radius","curve":"b","value":3},{"id":"t","type":"tangent","a":"a","b":"b"},
                         {"id":"ri","type":"radius","curve":"i","value":2},{"id":"ti","type":"tangent","a":"a","b":"i"}]}"#)
    }

    #[test]
    fn tangent_circles_external_and_internal() {
        let sk = tangent_circles();
        let mut x = sk.x0.clone();
        let sys = System::new(&sk, &x);
        let info = sys.solve(&mut x, &vec![false; sys.n]);
        assert!(info.converged);
        let d = (x[2] - x[0]).hypot(x[3] - x[1]);
        assert!((d - 8.0).abs() < 1e-9, "external: centre distance {d}");
        let di = (x[4] - x[0]).hypot(x[5] - x[1]);
        assert!((di - 3.0).abs() < 1e-9, "internal: centre distance {di}");
        assert!(sk.max_residual(&x) < 1e-9);
    }

    #[test]
    fn s1_reference_and_dof() {
        let sk = load("S1");
        let mut x = sk.x0.clone();
        let sys = System::new(&sk, &x);
        let info = sys.solve(&mut x, &vec![false; sys.n]);
        assert!(info.converged, "{info:?}");
        assert!(solver_common::ref_error(sk.reference.as_ref().unwrap(), &x) < 1e-8);
        assert_eq!(sys.dof(&x).0, 0);
    }

    #[test]
    fn s4_identifies_redundant_and_conflicting() {
        let sk = load("S4");
        let sys = System::new(&sk, &sk.x0);
        let d = sys.diagnose(&sk.x0);
        let ids = |v: &[usize]| v.iter().map(|&i| sk.constraints[i].id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&d.redundant), vec!["k_par"]);
        assert_eq!(ids(&d.conflicting), vec!["k_top60"]);
        assert_eq!(d.dof, 0);
    }

    #[test]
    fn s5_dof_is_3() {
        let sk = load("S5");
        let sys = System::new(&sk, &sk.x0);
        assert_eq!(sys.diagnose(&sk.x0).dof, 3);
    }

    // ---- degenerate input: must not panic or produce NaN state
    #[test]
    fn zero_length_line_does_not_panic() {
        let sk = sketch(r#"{"name":"Z","expected":{"dof":0,"redundant":[],"conflicting":[]},
          "entities":[{"id":"a","type":"point","x":1,"y":1},{"id":"b","type":"point","x":1,"y":1},
                      {"id":"c","type":"point","x":0,"y":0},{"id":"d","type":"point","x":5,"y":0},
                      {"id":"l","type":"line","p0":"a","p1":"b"},{"id":"m","type":"line","p0":"c","p1":"d"}],
          "constraints":[{"id":"p","type":"parallel","a":"l","b":"m"},{"id":"q","type":"angle","a":"l","b":"m","value":30},
                         {"id":"r","type":"distance","a":"c","b":"l","value":2}]}"#);
        let mut x = sk.x0.clone();
        let sys = System::new(&sk, &x);
        let _ = sys.solve(&mut x, &vec![false; sys.n]);
        assert!(x.iter().all(|v| v.is_finite()));
        let _ = sys.diagnose(&sk.x0);
    }

    #[test]
    fn coincident_points_distance_zero_target() {
        // distance constraint whose points start coincident (gradient undefined at the start)
        let sk = sketch(r#"{"name":"C","expected":{"dof":0,"redundant":[],"conflicting":[]},
          "entities":[{"id":"a","type":"point","x":0,"y":0},{"id":"b","type":"point","x":0,"y":0}],
          "constraints":[{"id":"f","type":"fixed","point":"a","x":0,"y":0},{"id":"d","type":"distance","a":"a","b":"b","value":3}]}"#);
        let mut x = sk.x0.clone();
        let sys = System::new(&sk, &x);
        let _ = sys.solve(&mut x, &vec![false; sys.n]);
        assert!(x.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn impossible_system_reports_not_converged() {
        // self-contradictory: a point fixed at two places
        let sk = sketch(r#"{"name":"X","expected":{"dof":0,"redundant":[],"conflicting":[]},
          "entities":[{"id":"a","type":"point","x":0,"y":0}],
          "constraints":[{"id":"f","type":"fixed","point":"a","x":0,"y":0},{"id":"g","type":"fixed","point":"a","x":1,"y":0}]}"#);
        let mut x = sk.x0.clone();
        let sys = System::new(&sk, &x);
        let info = sys.solve(&mut x, &vec![false; sys.n]);
        assert!(!info.converged);
        let d = sys.diagnose(&sk.x0);
        assert_eq!(d.conflicting, vec![1]);
    }

    #[test]
    fn tangent_line_arc_at_tangent_point() {
        // line tangent to an arc exactly where they meet (common fillet case) - converges, DOF sane
        let sk = load("S1");
        let sys = System::new(&sk, &sk.x0);
        let d = sys.diagnose(&sk.x0);
        assert!(d.redundant.is_empty() && d.conflicting.is_empty(), "{d:?}");
    }
}
