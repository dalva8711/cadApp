use solver_common::*;
use std::time::Instant;
fn main() {
    let name = std::env::args().nth(1).unwrap_or("S2".into());
    let sk = Sketch::load(&case_path(env!("CARGO_MANIFEST_DIR"), &name)).unwrap();
    let mut x = sk.x0.clone();
    let sys = solver_custom::System::new(&sk, &x);
    if name == "S2" { sys.solve(&mut x, &vec![false; sys.n_vars()]); }
    let d = sk.drag.clone().unwrap();
    let mode = sys.drag_mode(&x, d.point);
    let mut hist = std::collections::BTreeMap::new();
    let mut slow = vec![];
    for (i, t) in d.path.iter().enumerate() {
        let t0 = Instant::now();
        let (xn, info) = sys.drag_step(&x, d.point, *t, mode);
        let ms = t0.elapsed().as_secs_f64()*1e3;
        *hist.entry(info.iterations).or_insert(0) += 1;
        if ms > 3.0 { slow.push((i, info.iterations, info.converged, ms)); }
        x = xn;
    }
    println!("{mode:?} iters histogram {hist:?}\nslow {slow:?}");
}
