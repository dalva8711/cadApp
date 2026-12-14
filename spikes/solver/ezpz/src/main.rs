//! ezpz 0.2.29 (KittyCAD, MIT) adapter for the solver spike (task 1.16).
//! `cargo run --release` from this directory; writes ../results/ezpz.json (and ezpz-default.json
//! with ezpz's default Config, for reference).
//!
//! Mapping (canonical -> ezpz). The canonical variable index is used directly as the ezpz `Id`;
//! each arc gets one extra radius variable `r` with `DistanceVar(c, s, r)` and `DistanceVar(c, e, r)`
//! (equivalent to the canonical implicit arc equation: +1 var, +1 eq, same DOF).
//! - coincident -> PointsCoincident; horizontal/vertical -> Horizontal/Vertical
//! - parallel/perpendicular -> LinesAtAngle(Parallel/Perpendicular)
//! - tangent line-arc sharing an endpoint D -> LinesAtAngle(line, (center, D), Perpendicular)
//!   (same well-conditioned form the custom solver uses); otherwise LineTangentToCircle
//! - tangent circle-circle -> CircleTangentToCircle
//! - equal lines -> LinesEqualLength; equal curves -> ScalarEqual(r0, r1)
//! - distance p-p -> Distance; p-line -> PointLineDistance(sigma * v) (signed, side from x0)
//! - radius -> CircleRadius; angle -> LinesAtAngle(Other(deg)); fixed -> Fixed(x), Fixed(y)

use ezpz::datatypes::inputs::{DatumCircle, DatumDistance, DatumLineSegment, DatumPoint};
use ezpz::datatypes::{Angle, AngleKind};
use ezpz::{CircleSide, Config, Constraint, ConstraintRequest, Id, LineSide};
use solver_common::bench::{run, Candidate, Diag, SolveOut};
use solver_common::{Curve, Kind, Sketch};

fn dp(p: usize) -> DatumPoint {
    DatumPoint::new_xy((2 * p) as Id, (2 * p + 1) as Id)
}

struct Model {
    reqs: Vec<ConstraintRequest>,
    /// reqs[i] belongs to canonical constraint owner[i] (usize::MAX = implicit arc equation)
    owner: Vec<usize>,
    n_total: usize,
}

fn shared_endpoint(sk: &Sketch, l: usize, cu: Curve) -> Option<usize> {
    let Curve::Arc(a) = cu else { return None };
    let a = sk.arcs[a];
    for p in [sk.lines[l].p0, sk.lines[l].p1] {
        let g = sk.coincident_group(p);
        for d in [a.s, a.e] {
            if g.contains(&d) {
                return Some(d);
            }
        }
    }
    None
}

fn build(sk: &Sketch, x0: &[f64]) -> Model {
    let n = sk.n_vars();
    let arc_r = |a: usize| (n + a) as Id;
    let line = |l: usize| DatumLineSegment::new(dp(sk.lines[l].p0), dp(sk.lines[l].p1));
    let circ = |c: Curve| match c {
        Curve::Arc(a) => DatumCircle { center: dp(sk.arcs[a].c), radius: DatumDistance::new(arc_r(a)) },
        Curve::Circle(k) => DatumCircle {
            center: dp(sk.circles[k].c),
            radius: DatumDistance::new(sk.radius_var(k) as Id),
        },
    };
    let mut reqs = vec![];
    let mut owner = vec![];
    for (ai, a) in sk.arcs.iter().enumerate() {
        let r = DatumDistance::new(arc_r(ai));
        reqs.push(ConstraintRequest::highest_priority(Constraint::DistanceVar(dp(a.c), dp(a.s), r)));
        reqs.push(ConstraintRequest::highest_priority(Constraint::DistanceVar(dp(a.c), dp(a.e), r)));
        owner.push(usize::MAX);
        owner.push(usize::MAX);
    }
    for (ci, c) in sk.constraints.iter().enumerate() {
        let mut cs: Vec<Constraint> = vec![];
        match c.kind {
            Kind::Coincident(a, b) => cs.push(Constraint::PointsCoincident(dp(a), dp(b))),
            Kind::Horizontal(l) => cs.push(Constraint::Horizontal(line(l))),
            Kind::Vertical(l) => cs.push(Constraint::Vertical(line(l))),
            Kind::Parallel(a, b) => cs.push(Constraint::LinesAtAngle(line(a), line(b), AngleKind::Parallel)),
            Kind::Perpendicular(a, b) => {
                cs.push(Constraint::LinesAtAngle(line(a), line(b), AngleKind::Perpendicular))
            }
            Kind::TangentLineCurve(l, cu) => match shared_endpoint(sk, l, cu) {
                Some(d) => {
                    let center = circ(cu).center;
                    cs.push(Constraint::LinesAtAngle(
                        line(l),
                        DatumLineSegment::new(center, dp(d)),
                        AngleKind::Perpendicular,
                    ))
                }
                None => cs.push(Constraint::LineTangentToCircle(line(l), circ(cu), LineSide::Undefined)),
            },
            Kind::TangentCurveCurve(a, b) => {
                cs.push(Constraint::CircleTangentToCircle(circ(a), circ(b), CircleSide::Undefined))
            }
            Kind::EqualLines(a, b) => cs.push(Constraint::LinesEqualLength(line(a), line(b))),
            Kind::EqualCurves(a, b) => cs.push(Constraint::ScalarEqual(circ(a).radius.id, circ(b).radius.id)),
            Kind::DistPP(p, q, v) => cs.push(Constraint::Distance(dp(p), dp(q), v)),
            Kind::DistPL(p, l, v) => {
                let (p0, p1) = (sk.lines[l].p0, sk.lines[l].p1);
                let u = (x0[2 * p1] - x0[2 * p0], x0[2 * p1 + 1] - x0[2 * p0 + 1]);
                let w = (x0[2 * p] - x0[2 * p0], x0[2 * p + 1] - x0[2 * p0 + 1]);
                let sigma = if u.0 * w.1 - u.1 * w.0 < 0.0 { -1.0 } else { 1.0 };
                cs.push(Constraint::PointLineDistance(dp(p), line(l), sigma * v))
            }
            Kind::Radius(cu, v) => cs.push(Constraint::CircleRadius(circ(cu), v)),
            Kind::Angle(a, b, th) => cs.push(Constraint::LinesAtAngle(
                line(a),
                line(b),
                AngleKind::Other(Angle::from_radians(th)),
            )),
            Kind::Fixed(p, fx, fy) => {
                cs.push(Constraint::Fixed((2 * p) as Id, fx));
                cs.push(Constraint::Fixed((2 * p + 1) as Id, fy));
            }
        }
        for k in cs {
            reqs.push(ConstraintRequest::highest_priority(k));
            owner.push(ci);
        }
    }
    Model { reqs, owner, n_total: n + sk.arcs.len() }
}

fn guesses(sk: &Sketch, m: &Model, x: &[f64]) -> Vec<(Id, f64)> {
    let mut g: Vec<(Id, f64)> = x.iter().enumerate().map(|(i, v)| (i as Id, *v)).collect();
    for (ai, a) in sk.arcs.iter().enumerate() {
        let r = (x[2 * a.s] - x[2 * a.c]).hypot(x[2 * a.s + 1] - x[2 * a.c + 1]);
        g.push(((sk.n_vars() + ai) as Id, r));
    }
    debug_assert_eq!(g.len(), m.n_total);
    g
}

struct Ezpz {
    config: Config,
    label: String,
    drag: Option<(Model, usize, bool)>,
}

impl Ezpz {
    fn run_solve(&self, sk: &Sketch, m: &Model, extra: &[ConstraintRequest], x0: &[f64]) -> SolveOut {
        let mut reqs = m.reqs.clone();
        reqs.extend_from_slice(extra);
        match ezpz::solve(&reqs, guesses(sk, m, x0), self.config) {
            Ok(o) => SolveOut {
                x: o.final_values()[..sk.n_vars()].to_vec(),
                converged: o.converged() && o.is_satisfied(),
                iterations: o.iterations(),
            },
            Err(_) => SolveOut { x: x0.to_vec(), converged: false, iterations: 0 },
        }
    }
}

impl Candidate for Ezpz {
    fn name(&self) -> String {
        self.label.clone()
    }
    fn solve(&mut self, sk: &Sketch, x0: &[f64]) -> SolveOut {
        let m = build(sk, x0);
        self.run_solve(sk, &m, &[], x0)
    }
    fn diagnose(&mut self, sk: &Sketch, x0: &[f64]) -> Diag {
        let m = build(sk, x0);
        match ezpz::solve_analysis(&m.reqs, guesses(sk, &m, x0), self.config) {
            Ok(o) => {
                let under = o.analysis.underconstrained();
                let mut unsat: Vec<String> = o
                    .outcome
                    .unsatisfied()
                    .iter()
                    .map(|&i| match m.owner.get(i) {
                        Some(&c) if c < sk.constraints.len() => sk.constraints[c].id.clone(),
                        _ => format!("arc-implicit#{i}"),
                    })
                    .collect();
                unsat.dedup();
                let names: Vec<String> = under
                    .iter()
                    .map(|&id| {
                        let id = id as usize;
                        if id < 2 * sk.point_ids.len() {
                            format!("{}.{}", sk.point_ids[id / 2], if id % 2 == 0 { "x" } else { "y" })
                        } else {
                            format!("var{id}")
                        }
                    })
                    .collect();
                Diag {
                    dof: None, // ezpz exposes no DOF count, only the under-constrained variables
                    redundant: vec![], // no redundancy detection in the API
                    conflicting: unsat,
                    notes: format!(
                        "converged {}; {} under-constrained vars: [{}]; warnings {:?}",
                        o.outcome.converged(),
                        under.len(),
                        names.join(", "),
                        o.outcome.warnings()
                    ),
                }
            }
            Err(e) => Diag { notes: format!("FailureOutcome: {}", e.error()), ..Default::default() },
        }
    }
    fn drag_begin(&mut self, sk: &Sketch, x: &[f64], point: usize) {
        // ezpz has no rank query; probe: can the point be pinned 0.1 mm away and still satisfy all?
        let m = build(sk, x);
        let pin = |tx: f64, ty: f64| {
            [
                ConstraintRequest::highest_priority(Constraint::Fixed((2 * point) as Id, tx)),
                ConstraintRequest::highest_priority(Constraint::Fixed((2 * point + 1) as Id, ty)),
            ]
        };
        let (tx, ty) = (x[2 * point] + 0.1, x[2 * point + 1] + 0.1);
        let mut probe = x.to_vec();
        probe[2 * point] = tx;
        probe[2 * point + 1] = ty;
        let out = self.run_solve(sk, &m, &pin(tx, ty), &probe);
        let fix = out.converged && sk.max_residual(&out.x) < 1e-9;
        eprintln!("[{}] ezpz drag mode for {}: {}", sk.name, sk.point_ids[point], if fix { "Fix" } else { "Project" });
        self.drag = Some((m, point, fix));
    }
    fn drag_step(&mut self, sk: &Sketch, x_prev: &[f64], target: [f64; 2]) -> SolveOut {
        let Some((m, point, fix)) = &self.drag else {
            return SolveOut { x: x_prev.to_vec(), converged: false, iterations: 0 };
        };
        let mut x0 = x_prev.to_vec();
        x0[2 * point] = target[0];
        x0[2 * point + 1] = target[1];
        if *fix {
            let pin = [
                ConstraintRequest::highest_priority(Constraint::Fixed((2 * point) as Id, target[0])),
                ConstraintRequest::highest_priority(Constraint::Fixed((2 * point + 1) as Id, target[1])),
            ];
            let out = self.run_solve(sk, m, &pin, &x0);
            if out.converged {
                return out;
            }
        }
        // project: warm start with the point at the target, no pin (ezpz has no soft target
        // other than per-constraint weights, which would also soften the real constraints)
        self.run_solve(sk, m, &[], &x0)
    }
    fn drag_note(&self) -> String {
        "mouse-down probe (pin the point 0.1 mm away) picks Fix (highest-priority Fixed on the dragged \
         point) or Project (warm start with the point at the target, unpinned); ezpz rebuilds its \
         model on every solve call (stateless API)"
            .into()
    }
}

fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let _ = std::fs::create_dir_all(format!("{dir}/results"));
    run(
        &mut Ezpz {
            config: Config::default().with_convergence_tolerance(1e-11).with_max_iterations(100),
            label: "ezpz 0.2.29 (tol 1e-11, 100 iters)".into(),
            drag: None,
        },
        &format!("{dir}/cases"),
        &format!("{dir}/results/ezpz.json"),
    );
    if std::env::args().any(|a| a == "--default-config") {
        run(
            &mut Ezpz { config: Config::default(), label: "ezpz 0.2.29 (default Config)".into(), drag: None },
            &format!("{dir}/cases"),
            &format!("{dir}/results/ezpz-default.json"),
        );
    }
}
