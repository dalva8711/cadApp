//! Timing and crash containment.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use crate::row::{Row, Status};

/// Run `f` `n` times (at least once) and return the median wall time in ms
/// together with the last run's output. For even `n` the median is the mean
/// of the two middle samples.
pub fn time_median<T>(n: usize, mut f: impl FnMut() -> T) -> (f64, T) {
    let n = n.max(1);
    let mut samples = Vec::with_capacity(n);
    let mut last = None;
    for _ in 0..n {
        let t0 = Instant::now();
        let out = f();
        samples.push(t0.elapsed().as_secs_f64() * 1e3);
        last = Some(out);
    }
    samples.sort_by(f64::total_cmp);
    let mid = samples.len() / 2;
    let median = if samples.len() % 2 == 1 {
        samples[mid]
    } else {
        0.5 * (samples[mid - 1] + samples[mid])
    };
    match last {
        Some(out) => (median, out),
        // Unreachable: n >= 1. Kept panic-free by re-running once.
        None => (median, f()),
    }
}

/// Run one case, converting a Rust panic into a `status = panic` row.
///
/// This cannot catch a process **abort** (e.g. an uncaught C++ exception
/// through FFI, `std::process::abort`, a segfault). For cases that may abort
/// (K11, and any case on an FFI kernel), use [`run_case_isolated`].
pub fn run_case(kernel: &str, case: &str, f: impl FnOnce() -> Row) -> Row {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(row) => row,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic payload".to_owned());
            Row::outcome(kernel, case, Status::Panic, Some(format!("panic: {msg}")))
        }
    }
}

/// Command-line flag that puts an adapter binary into single-case child mode.
pub const CHILD_FLAG: &str = "--kbench-child";
/// Prefix of the stdout line that carries the child's row.
pub const CHILD_ROW_PREFIX: &str = "KBENCH_ROW ";

/// In an adapter's `main`, returns `Some(case)` when this process was spawned
/// by [`run_case_isolated`]. The adapter must then run exactly that case via
/// [`run_case`], pass the row to [`emit_child_row`], and exit.
pub fn child_case() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == CHILD_FLAG {
            return args.next();
        }
    }
    None
}

/// Print the child's row on stdout in the format [`run_case_isolated`] parses.
pub fn emit_child_row(row: &Row) {
    println!("{CHILD_ROW_PREFIX}{}", row.to_json_line());
}

/// Run `case` in a child copy of the current executable (`<exe> --kbench-child
/// <case>`), so that an abort or crash is recorded as `status = panic`
/// instead of killing the whole benchmark.
pub fn run_case_isolated(kernel: &str, case: &str) -> Row {
    match std::env::current_exe() {
        Ok(exe) => run_case_isolated_with(&exe, kernel, case),
        Err(e) => Row::error(kernel, case, format!("current_exe: {e}")),
    }
}

/// [`run_case_isolated`] with an explicit executable path.
pub fn run_case_isolated_with(exe: &Path, kernel: &str, case: &str) -> Row {
    let out = match Command::new(exe).arg(CHILD_FLAG).arg(case).output() {
        Ok(o) => o,
        Err(e) => return Row::error(kernel, case, format!("spawn {}: {e}", exe.display())),
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed = stdout
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix(CHILD_ROW_PREFIX))
        .map(serde_json::from_str::<Row>);
    match parsed {
        Some(Ok(row)) if out.status.success() => row,
        Some(Ok(mut row)) => {
            row.note(format!(
                "child exited with {} after emitting its row",
                out.status
            ));
            row
        }
        Some(Err(e)) => Row::error(kernel, case, format!("child row unparsable: {e}")),
        None => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let tail: String = stderr.lines().rev().take(3).collect::<Vec<_>>().join(" | ");
            Row::outcome(
                kernel,
                case,
                Status::Panic,
                Some(format!(
                    "process died: {} ({})",
                    describe_exit(&out.status),
                    tail
                )),
            )
        }
    }
}

fn describe_exit(status: &std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return format!("killed by signal {sig}");
        }
    }
    format!("{status}")
}
