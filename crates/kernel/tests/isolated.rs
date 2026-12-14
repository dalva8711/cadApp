//! Task 1.22 / ADR 0003 §2.4: no input may panic or abort.
//!
//! An OCCT abort can't be caught in-process, so each case here runs in a **child process**: this
//! test binary re-runs itself with only the `child_entry` test selected and the case in an
//! environment variable (the benchmark's `run_case_isolated` pattern). The parent counts a case
//! as passed only if the child **exits successfully and** printed exactly one result line, so a
//! crash after the result was printed still fails (measurement-review.md H1-H3).

mod common;

use cad_kernel::{
    KernelError, MAX_CHORDAL_TOL_MM, MAX_LENGTH_MM, MIN_CHORDAL_TOL_MM, MIN_LENGTH_MM, make_box,
    tessellate,
};
use proptest::prelude::*;
use std::process::Command;

const CHILD_ENV: &str = "CAD_KERNEL_ISOLATED_CASE";
const RESULT_PREFIX: &str = "CAD_KERNEL_RESULT ";

/// What the child observed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    /// Box built, tessellated, and every mesh check passed.
    Ok,
    /// `make_box` rejected this parameter before FFI.
    BoxInvalid(String),
    /// `tessellate` rejected this parameter before FFI.
    TessInvalid(String),
    /// Anything else (kernel error, invalid result, failed mesh check). Always a failure.
    Other(String),
}

fn run_case(dx: f64, dy: f64, dz: f64, tol: f64) -> Outcome {
    let tag = |e: KernelError| match e {
        KernelError::InvalidInput { param, .. } => param.to_owned(),
        other => format!("other: {other}"),
    };
    let solid = match make_box(dx, dy, dz) {
        Ok(s) => s,
        Err(e @ KernelError::InvalidInput { .. }) => return Outcome::BoxInvalid(tag(e)),
        Err(e) => return Outcome::Other(format!("make_box: {e}")),
    };
    let mesh = match tessellate(&solid, tol) {
        Ok(m) => m,
        Err(e @ KernelError::InvalidInput { .. }) => return Outcome::TessInvalid(tag(e)),
        Err(e) => return Outcome::Other(format!("tessellate: {e}")),
    };
    match common::check_box_mesh(&mesh, dx, dy, dz) {
        Ok(()) => Outcome::Ok,
        Err(why) => Outcome::Other(format!("mesh check: {why}")),
    }
}

fn encode(o: &Outcome) -> String {
    match o {
        Outcome::Ok => "ok".to_owned(),
        Outcome::BoxInvalid(p) => format!("box_invalid {p}"),
        Outcome::TessInvalid(p) => format!("tess_invalid {p}"),
        Outcome::Other(s) => format!("other {}", s.replace('\n', " ")),
    }
}

fn decode(s: &str) -> Outcome {
    let (kind, rest) = s.split_once(' ').unwrap_or((s, ""));
    match kind {
        "ok" => Outcome::Ok,
        "box_invalid" => Outcome::BoxInvalid(rest.to_owned()),
        "tess_invalid" => Outcome::TessInvalid(rest.to_owned()),
        _ => Outcome::Other(rest.to_owned()),
    }
}

/// Entry point for the child process. A no-op in a normal test run.
#[test]
fn child_entry() {
    let Ok(case) = std::env::var(CHILD_ENV) else {
        return;
    };
    let v: Vec<f64> = case
        .split(',')
        .map(|h| f64::from_bits(u64::from_str_radix(h, 16).unwrap()))
        .collect();
    let outcome = run_case(v[0], v[1], v[2], v[3]);
    // Leading newline: libtest prints the test name on the same line under `--nocapture`.
    println!("\n{RESULT_PREFIX}{}", encode(&outcome));
}

/// Run one case in a child process. `Err` means the child crashed, panicked, or misreported.
fn run_isolated(dx: f64, dy: f64, dz: f64, tol: f64) -> Result<Outcome, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let case = [dx, dy, dz, tol]
        .map(|x| format!("{:016x}", x.to_bits()))
        .join(",");
    let out = Command::new(exe)
        .args(["child_entry", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, &case)
        .output()
        .map_err(|e| format!("spawn: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout
        .lines()
        .filter_map(|l| {
            l.find(RESULT_PREFIX)
                .map(|at| &l[at + RESULT_PREFIX.len()..])
        })
        .collect();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "child for ({dx:e}, {dy:e}, {dz:e}, tol {tol:e}) exited with {} after {} result line(s); stderr: {}",
            out.status,
            lines.len(),
            stderr.lines().rev().take(5).collect::<Vec<_>>().join(" | ")
        ));
    }
    match lines.as_slice() {
        [one] => Ok(decode(one)),
        other => Err(format!("expected one result line, got {other:?}")),
    }
}

fn in_range(x: f64, min: f64, max: f64) -> bool {
    x.is_finite() && (min..=max).contains(&x)
}

/// The outcome the API contract promises for these inputs.
fn expected(dx: f64, dy: f64, dz: f64, tol: f64) -> Outcome {
    for (name, v) in [("dx", dx), ("dy", dy), ("dz", dz)] {
        if !in_range(v, MIN_LENGTH_MM, MAX_LENGTH_MM) {
            return Outcome::BoxInvalid(name.to_owned());
        }
    }
    if !in_range(tol, MIN_CHORDAL_TOL_MM, MAX_CHORDAL_TOL_MM) {
        return Outcome::TessInvalid("chordal_tol_mm".to_owned());
    }
    Outcome::Ok
}

fn check(dx: f64, dy: f64, dz: f64, tol: f64) -> Result<(), String> {
    let got = run_isolated(dx, dy, dz, tol)?;
    let want = expected(dx, dy, dz, tol);
    if got == want {
        Ok(())
    } else {
        Err(format!(
            "({dx:e}, {dy:e}, {dz:e}, tol {tol:e}): got {got:?}, want {want:?}"
        ))
    }
}

/// Values chosen to hit every validation branch and the boundaries.
const EDGE_VALUES: &[f64] = &[
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    0.0,
    -0.0,
    -1.0,
    f64::MIN_POSITIVE / 4.0, // subnormal
    1e-7,
    MIN_LENGTH_MM,
    1.0,
    MAX_LENGTH_MM,
    MAX_LENGTH_MM * 1.000_001,
    f64::MAX,
];

#[test]
fn edge_values_never_crash_in_a_child_process() {
    let mut failures = Vec::new();
    for &v in EDGE_VALUES {
        for case in [
            [v, 10.0, 10.0, 0.01],
            [10.0, v, 10.0, 0.01],
            [10.0, 10.0, v, 0.01],
            [v, v, v, 0.01],
            [10.0, 10.0, 10.0, v],
        ] {
            if let Err(e) = check(case[0], case[1], case[2], case[3]) {
                failures.push(e);
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The harness must notice a crash: a child that aborts after printing its result fails.
#[test]
fn harness_detects_a_crashing_child() {
    if std::env::var(CHILD_ENV).is_ok() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = Command::new(exe)
        .args(["crash_entry", "--exact", "--nocapture", "--test-threads=1"])
        .env("CAD_KERNEL_CRASH", "1")
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&out.stdout).contains(RESULT_PREFIX);
    assert!(printed && !out.status.success());
}

/// Helper for `harness_detects_a_crashing_child`: prints a result, then aborts.
#[test]
fn crash_entry() {
    if std::env::var("CAD_KERNEL_CRASH").is_ok() {
        println!("{RESULT_PREFIX}ok");
        std::process::abort();
    }
}

/// Lengths: arbitrary `f64` bit patterns (NaN, ±∞, subnormals, huge), special values, and the
/// valid range sampled uniformly and log-uniformly.
fn length() -> impl Strategy<Value = f64> {
    prop_oneof![
        2 => proptest::num::f64::ANY,
        1 => proptest::sample::select(EDGE_VALUES.to_vec()),
        2 => MIN_LENGTH_MM..=MAX_LENGTH_MM,
        2 => (MIN_LENGTH_MM.log10()..=MAX_LENGTH_MM.log10()).prop_map(|e| 10f64.powf(e)),
    ]
}

fn tolerance() -> impl Strategy<Value = f64> {
    prop_oneof![
        1 => proptest::num::f64::ANY,
        3 => MIN_CHORDAL_TOL_MM..=MAX_CHORDAL_TOL_MM,
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// Every input returns `Ok` with a valid box mesh or the promised `InvalidInput`, and never
    /// panics or aborts (each case in its own child process).
    #[test]
    fn random_inputs_never_crash_in_a_child_process(
        dx in length(), dy in length(), dz in length(), tol in tolerance()
    ) {
        if std::env::var(CHILD_ENV).is_ok() {
            return Ok(());
        }
        check(dx, dy, dz, tol).map_err(TestCaseError::fail)?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// The same property in-process, with more cases. An abort here also fails the run (the whole
    /// test binary dies), just without shrinking.
    #[test]
    fn random_inputs_match_the_contract_in_process(
        dx in length(), dy in length(), dz in length(), tol in tolerance()
    ) {
        if std::env::var(CHILD_ENV).is_ok() {
            return Ok(());
        }
        prop_assert_eq!(run_case(dx, dy, dz, tol), expected(dx, dy, dz, tol));
    }
}
