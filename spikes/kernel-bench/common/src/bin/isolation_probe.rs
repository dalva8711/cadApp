//! Test-only probe for `run_case_isolated` (see tests/isolated.rs).
//! Child mode: `--kbench-child <ok|panic|abort|silent>`.

use kernel_bench_common::{box_mesh, check_mesh, child_case, emit_child_row, run_case, Row};

fn main() {
    let Some(case) = child_case() else {
        eprintln!("isolation-probe: run with --kbench-child <ok|panic|abort|silent>");
        return;
    };
    match case.as_str() {
        "abort" => std::process::abort(),
        "silent" => return,
        _ => {}
    }
    let row = run_case("probe", &case, || {
        if case == "panic" {
            panic!("probe panic");
        }
        Row::from_mesh(
            "probe",
            &case,
            &check_mesh(&box_mesh([0.0; 3], [1.0, 2.0, 3.0])),
        )
    });
    emit_child_row(&row);
}
