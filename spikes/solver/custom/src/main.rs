//! Benchmark runner for the custom solver. `cargo run --release` from this directory.
//! Writes ../results/custom.json (and custom-distance-tangent.json for the ablation).

use solver_common::bench::{run, Candidate, Diag, SolveOut};
use solver_common::Sketch;
use solver_custom::{DragMode, System};

struct Custom {
    endpoint_tangent: bool,
    drag: Option<(System, usize, DragMode)>,
}

impl Candidate for Custom {
    fn name(&self) -> String {
        if self.endpoint_tangent {
            "custom LM (nalgebra, dense, analytic J)".into()
        } else {
            "custom LM, distance-form tangent (ablation)".into()
        }
    }
    fn solve(&mut self, sk: &Sketch, x0: &[f64]) -> SolveOut {
        let sys = System::new_with(sk, x0, self.endpoint_tangent);
        let mut x = x0.to_vec();
        let info = sys.solve(&mut x, &vec![false; sys.n_vars()]);
        SolveOut { x, converged: info.converged, iterations: info.iterations }
    }
    fn diagnose(&mut self, sk: &Sketch, x0: &[f64]) -> Diag {
        let sys = System::new_with(sk, x0, self.endpoint_tangent);
        let d = sys.diagnose(x0);
        let id = |i: usize| sk.constraints[i].id.clone();
        Diag {
            dof: Some(d.dof),
            redundant: d.redundant.iter().map(|&i| id(i)).collect(),
            conflicting: d.conflicting.iter().map(|&i| id(i)).collect(),
            notes: format!(
                "rank {}; groups: {}",
                d.rank,
                d.groups
                    .iter()
                    .map(|(c, g)| format!(
                        "{} <- [{}]",
                        id(*c),
                        g.iter().map(|&k| if k < sk.constraints.len() { id(k) } else { format!("arc#{k}") }).collect::<Vec<_>>().join(", ")
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }
    }
    fn drag_begin(&mut self, sk: &Sketch, x: &[f64], point: usize) {
        let sys = System::new_with(sk, x, self.endpoint_tangent);
        let mode = sys.drag_mode(x, point);
        eprintln!("[{}] drag mode for {}: {:?}", sk.name, sk.point_ids[point], mode);
        self.drag = Some((sys, point, mode));
    }
    fn drag_step(&mut self, _sk: &Sketch, x_prev: &[f64], target: [f64; 2]) -> SolveOut {
        let Some((sys, point, mode)) = &self.drag else {
            return SolveOut { x: x_prev.to_vec(), converged: false, iterations: 0 };
        };
        let (x, info) = sys.drag_step(x_prev, *point, target, *mode);
        SolveOut { x, converged: info.converged, iterations: info.iterations }
    }
    fn drag_note(&self) -> String {
        "mouse-down rank test picks Fix (temporary fix of the dragged point) or Project (warm start \
         with the point moved to the target, solve unfixed); System compiled once per drag"
            .into()
    }
}

fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let _ = std::fs::create_dir_all(format!("{dir}/results"));
    run(
        &mut Custom { endpoint_tangent: true, drag: None },
        &format!("{dir}/cases"),
        &format!("{dir}/results/custom.json"),
    );
    if std::env::args().any(|a| a == "--ablation") {
        run(
            &mut Custom { endpoint_tangent: false, drag: None },
            &format!("{dir}/cases"),
            &format!("{dir}/results/custom-distance-tangent.json"),
        );
    }
}
