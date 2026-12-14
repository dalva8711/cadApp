//! The benchmark harness shared by every candidate. Everything that decides pass/fail lives here,
//! so adapters cannot grade themselves: they return raw canonical states and diagnostics; the
//! harness times the calls, runs the independent checker, and evaluates the gates.

use crate::*;
use serde::Serialize;
use std::time::Instant;

/// Result of one solve, in canonical layout.
pub struct SolveOut {
    pub x: Vec<f64>,
    /// What the solver itself claims.
    pub converged: bool,
    pub iterations: usize,
}

/// Diagnostics as reported by the candidate.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Diag {
    /// Degrees of freedom, if the candidate can report a count.
    pub dof: Option<i64>,
    /// Constraint ids flagged as redundant (consistent but dependent).
    pub redundant: Vec<String>,
    /// Constraint ids flagged as conflicting.
    pub conflicting: Vec<String>,
    /// Anything else the candidate reports (e.g. the dependency groups, under-constrained vars).
    pub notes: String,
}

pub trait Candidate {
    fn name(&self) -> String;
    fn solve(&mut self, sk: &Sketch, x0: &[f64]) -> SolveOut;
    fn diagnose(&mut self, sk: &Sketch, x0: &[f64]) -> Diag;
    /// Called once at mouse-down (not timed per step, but timed and reported separately).
    fn drag_begin(&mut self, sk: &Sketch, x: &[f64], point: usize);
    /// One mouse-move: return the new canonical state (warm-started from `x_prev`).
    fn drag_step(&mut self, sk: &Sketch, x_prev: &[f64], target: [f64; 2]) -> SolveOut;
    /// Free-form note on how drag is implemented.
    fn drag_note(&self) -> String;
}

#[derive(Serialize)]
pub struct CaseRow {
    pub case: String,
    pub n_vars: usize,
    pub n_constraints: usize,
    pub claims_converged: bool,
    pub iterations: usize,
    pub max_residual: f64,
    pub pass_residual_gate: bool,
    pub ref_error_mm: Option<f64>,
    pub solve_ms_median_of_20: f64,
}

#[derive(Serialize)]
pub struct SweepRow {
    pub case: String,
    pub amplitude_mm: f64,
    pub seeds: usize,
    pub converged: usize,
    pub nan: usize,
    /// Only for cases with a unique reference: converged AND on the design branch (1e-6 mm).
    pub on_reference_branch: Option<usize>,
}

#[derive(Serialize)]
pub struct DiagRow {
    pub case: String,
    pub expected_dof: i64,
    pub expected_redundant: Vec<String>,
    pub expected_conflicting: Vec<String>,
    pub reported: Diag,
    pub dof_correct: bool,
    pub redundant_correct: bool,
    pub conflicting_correct: bool,
    pub diagnose_ms: f64,
    /// S4 only: after a full solve, how many constraints the independent checker finds violated.
    pub violated_after_solve: Vec<String>,
}

#[derive(Serialize)]
pub struct DragRow {
    pub case: String,
    pub steps: usize,
    pub repetitions: usize,
    pub step_ms: Stats,
    pub drag_begin_ms: f64,
    pub max_jump_mm: f64,
    pub jumps_over_gate: usize,
    pub analytic_max_step_mm: Option<f64>,
    pub max_step_residual: f64,
    pub steps_failing_residual_gate: usize,
    pub max_target_miss_mm: f64,
    pub pass_p95_gate: bool,
    pub pass_stability_gate: bool,
}

#[derive(Serialize)]
pub struct Report {
    pub candidate: String,
    pub drag_note: String,
    pub cases: Vec<CaseRow>,
    pub sweeps: Vec<SweepRow>,
    pub diagnostics: Vec<DiagRow>,
    pub drags: Vec<DragRow>,
    pub scaling: Vec<ScaleRow>,
}

/// Scaling probe: S2 replicated k times (cases/scale/S2x<k>.json).
#[derive(Serialize)]
pub struct ScaleRow {
    pub case: String,
    pub n_vars: usize,
    pub n_constraints: usize,
    pub solve_ms_median_of_5: f64,
    pub max_residual: f64,
    pub drag_step_ms: Stats,
    pub drag_max_residual: f64,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn same_set(a: &[String], b: &[String]) -> bool {
    let mut a = a.to_vec();
    let mut b = b.to_vec();
    a.sort();
    b.sort();
    a == b
}

pub fn run(c: &mut dyn Candidate, cases_dir: &str, out_path: &str) -> Report {
    let load = |n: &str| match Sketch::load(&format!("{cases_dir}/{n}.json")) {
        Ok(s) => s,
        Err(e) => panic!("cannot load case {n}: {e}"), // harness-only; cases are ours
    };
    let names = ["S1", "S2", "S3", "S4", "S5"];
    let sketches: Vec<Sketch> = names.iter().map(|n| load(n)).collect();
    let mut rep = Report {
        candidate: c.name(),
        drag_note: c.drag_note(),
        cases: vec![],
        sweeps: vec![],
        diagnostics: vec![],
        drags: vec![],
        scaling: vec![],
    };

    // 1. Plain solves from the JSON initial guess.
    for sk in &sketches {
        let out = c.solve(sk, &sk.x0);
        let mut times = vec![];
        for _ in 0..20 {
            let t = Instant::now();
            let _ = c.solve(sk, &sk.x0);
            times.push(ms(t));
        }
        let res = sk.max_residual(&out.x);
        rep.cases.push(CaseRow {
            case: sk.name.clone(),
            n_vars: sk.n_vars(),
            n_constraints: sk.constraints.len(),
            claims_converged: out.converged,
            iterations: out.iterations,
            max_residual: res,
            pass_residual_gate: res < RESIDUAL_GATE,
            ref_error_mm: sk.reference.as_ref().map(|r| ref_error(r, &out.x)),
            solve_ms_median_of_20: Stats::of(&times).p50,
        });
    }

    // 2. Robustness sweep on S1, S2, S5 (the rubric's convergence cases).
    for sk in sketches.iter().filter(|s| ["S1", "S2", "S5"].contains(&s.name.as_str())) {
        for amp in [1.0, 2.5] {
            let seeds = 50;
            let (mut conv, mut nan, mut on_ref) = (0, 0, 0);
            for seed in 1..=seeds as u64 {
                let x0 = perturb(sk, &sk.x0, amp, seed * 7919 + (amp * 10.0) as u64);
                let out = c.solve(sk, &x0);
                if out.x.iter().any(|v| v.is_nan()) {
                    nan += 1;
                }
                if sk.max_residual(&out.x) < RESIDUAL_GATE {
                    conv += 1;
                    if let Some(r) = &sk.reference {
                        if ref_error(r, &out.x) < 1e-6 {
                            on_ref += 1;
                        }
                    }
                }
            }
            rep.sweeps.push(SweepRow {
                case: sk.name.clone(),
                amplitude_mm: amp,
                seeds,
                converged: conv,
                nan,
                on_reference_branch: sk.reference.as_ref().map(|_| on_ref),
            });
        }
    }

    // 3. Diagnostics.
    for sk in &sketches {
        let t = Instant::now();
        let d = c.diagnose(sk, &sk.x0);
        let dt = ms(t);
        let full = c.solve(sk, &sk.x0);
        let chk = sk.check(&full.x);
        let violated = sk
            .constraints
            .iter()
            .zip(&chk)
            .filter(|(_, r)| !(**r < 1e-6))
            .map(|(c, _)| c.id.clone())
            .collect();
        rep.diagnostics.push(DiagRow {
            case: sk.name.clone(),
            expected_dof: sk.expected.dof,
            expected_redundant: sk.expected.redundant.clone(),
            expected_conflicting: sk.expected.conflicting.clone(),
            dof_correct: d.dof == Some(sk.expected.dof),
            redundant_correct: same_set(&d.redundant, &sk.expected.redundant),
            conflicting_correct: same_set(&d.conflicting, &sk.expected.conflicting),
            reported: d,
            diagnose_ms: dt,
            violated_after_solve: violated,
        });
    }

    // 4. Drag (S2 and S3), 5 repetitions of the 200-step path.
    for sk in sketches.iter().filter(|s| s.drag.is_some()) {
        let Some(drag) = sk.drag.clone() else { continue };
        let start = if drag.start_from_solved { c.solve(sk, &sk.x0).x } else { sk.x0.clone() };
        let exclude = sk.coincident_group(drag.point);
        let reps = 5;
        let mut times = vec![];
        let (mut max_jump_v, mut jumps_over, mut max_res, mut res_fail, mut max_miss) =
            (0.0f64, 0, 0.0f64, 0, 0.0f64);
        let mut begin_ms = 0.0;
        for _ in 0..reps {
            let mut x = start.clone();
            let t = Instant::now();
            c.drag_begin(sk, &x, drag.point);
            begin_ms = ms(t);
            for tgt in &drag.path {
                let t = Instant::now();
                let out = c.drag_step(sk, &x, *tgt);
                times.push(ms(t));
                let j = max_jump(sk, &x, &out.x, &exclude);
                max_jump_v = max_jump_v.max(j);
                if !(j <= JUMP_GATE_MM) {
                    jumps_over += 1;
                }
                let r = sk.max_residual(&out.x);
                max_res = max_res.max(r);
                if !(r < RESIDUAL_GATE) {
                    res_fail += 1;
                }
                let p = drag.point;
                let miss = (out.x[2 * p] - tgt[0]).hypot(out.x[2 * p + 1] - tgt[1]);
                max_miss = max_miss.max(if miss.is_nan() { f64::INFINITY } else { miss });
                x = out.x;
            }
        }
        let st = Stats::of(&times);
        let analytic = if sk.name == "S3" {
            // recorded by the generator; re-read to report alongside the measurement
            std::fs::read_to_string(format!("{cases_dir}/S3.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v["drag"]["analytic_max_step_mm_non_dragged"].as_f64())
        } else {
            None
        };
        rep.drags.push(DragRow {
            case: sk.name.clone(),
            steps: drag.path.len(),
            repetitions: reps,
            step_ms: st,
            drag_begin_ms: begin_ms,
            max_jump_mm: max_jump_v,
            jumps_over_gate: jumps_over,
            analytic_max_step_mm: analytic,
            max_step_residual: max_res,
            steps_failing_residual_gate: res_fail,
            max_target_miss_mm: max_miss,
            pass_p95_gate: st.p95 < DRAG_P95_GATE_MS,
            pass_stability_gate: jumps_over == 0,
        });
    }

    // 5. Scaling probe.
    for k in [5, 10] {
        let Ok(sk) = Sketch::load(&format!("{cases_dir}/scale/S2x{k}.json")) else { continue };
        let x0 = perturb(&sk, &sk.x0, 1.0, 1);
        let mut times = vec![];
        let mut out = c.solve(&sk, &x0);
        for _ in 0..5 {
            let t = Instant::now();
            out = c.solve(&sk, &x0);
            times.push(ms(t));
        }
        let res = sk.max_residual(&out.x);
        let Some(drag) = sk.drag.clone() else { continue };
        let mut x = out.x.clone();
        c.drag_begin(&sk, &x, drag.point);
        let mut dt = vec![];
        let mut dres = 0.0f64;
        for tgt in &drag.path {
            let t = Instant::now();
            let o = c.drag_step(&sk, &x, *tgt);
            dt.push(ms(t));
            dres = dres.max(sk.max_residual(&o.x));
            x = o.x;
        }
        rep.scaling.push(ScaleRow {
            case: sk.name.clone(),
            n_vars: sk.n_vars(),
            n_constraints: sk.constraints.len(),
            solve_ms_median_of_5: Stats::of(&times).p50,
            max_residual: res,
            drag_step_ms: Stats::of(&dt),
            drag_max_residual: dres,
        });
    }

    if let Ok(j) = serde_json::to_string_pretty(&rep) {
        let _ = std::fs::write(out_path, j);
    }
    print_report(&rep);
    rep
}

pub fn print_report(r: &Report) {
    for s in &r.scaling {
        println!(
            "scale {}: vars {} cons {} | solve {:.2} ms res {:.1e} | drag p50 {:.3} p95 {:.3} max {:.3} ms res {:.1e}",
            s.case, s.n_vars, s.n_constraints, s.solve_ms_median_of_5, s.max_residual,
            s.drag_step_ms.p50, s.drag_step_ms.p95, s.drag_step_ms.max, s.drag_max_residual
        );
    }
    println!("== {} ==", r.candidate);
    println!("drag: {}", r.drag_note);
    for c in &r.cases {
        println!(
            "{}: vars {} cons {} | claims_conv {} iters {} | max_res {:.2e} gate {} | ref_err {:?} | solve {:.3} ms",
            c.case, c.n_vars, c.n_constraints, c.claims_converged, c.iterations, c.max_residual,
            c.pass_residual_gate, c.ref_error_mm.map(|e| format!("{e:.1e}")), c.solve_ms_median_of_20
        );
    }
    for s in &r.sweeps {
        println!(
            "sweep {} amp {} mm: converged {}/{} nan {} on_ref {:?}",
            s.case, s.amplitude_mm, s.converged, s.seeds, s.nan, s.on_reference_branch
        );
    }
    for d in &r.diagnostics {
        println!(
            "diag {}: dof {:?} (exp {}) ok={} | redundant {:?} ok={} | conflicting {:?} ok={} | {:.2} ms | violated after solve {:?}\n   notes: {}",
            d.case, d.reported.dof, d.expected_dof, d.dof_correct, d.reported.redundant,
            d.redundant_correct, d.reported.conflicting, d.conflicting_correct, d.diagnose_ms,
            d.violated_after_solve, d.reported.notes
        );
    }
    for d in &r.drags {
        println!(
            "drag {}: {}x{} steps | p50 {:.3} ms p95 {:.3} ms max {:.3} ms | begin {:.3} ms | max_jump {:.3} mm (analytic {:?}) over_gate {} | max_res {:.1e} fails {} | max_miss {:.3} mm | p95_gate {} stability_gate {}",
            d.case, d.repetitions, d.steps, d.step_ms.p50, d.step_ms.p95, d.step_ms.max,
            d.drag_begin_ms, d.max_jump_mm, d.analytic_max_step_mm, d.jumps_over_gate,
            d.max_step_residual, d.steps_failing_residual_gate, d.max_target_miss_mm,
            d.pass_p95_gate, d.pass_stability_gate
        );
    }
}
