use std::path::Path;

use kernel_bench_common::{run_case_isolated_with, Status};

fn probe() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_isolation-probe"))
}

#[test]
fn child_ok_row_comes_back() {
    let r = run_case_isolated_with(probe(), "probe", "ok");
    assert_eq!(r.status, Status::Pass, "{:?}", r.reason);
    assert_eq!(r.volume, Some(6.0));
}

#[test]
fn child_panic_is_caught_in_child() {
    let r = run_case_isolated_with(probe(), "probe", "panic");
    assert_eq!(r.status, Status::Panic);
    assert_eq!(r.reason.as_deref(), Some("panic: probe panic"));
}

#[test]
fn child_abort_is_recorded_as_panic() {
    let r = run_case_isolated_with(probe(), "probe", "abort");
    assert_eq!(r.status, Status::Panic);
    let reason = r.reason.unwrap();
    assert!(reason.contains("signal 6"), "{reason}");
}

#[test]
fn child_without_row_is_recorded_as_panic() {
    let r = run_case_isolated_with(probe(), "probe", "silent");
    assert_eq!(r.status, Status::Panic);
    assert!(r.reason.unwrap().starts_with("process died"));
}

#[test]
fn missing_exe_is_an_error_row() {
    let r = run_case_isolated_with(Path::new("/nonexistent/kbench"), "probe", "ok");
    assert_eq!(r.status, Status::Error);
}
