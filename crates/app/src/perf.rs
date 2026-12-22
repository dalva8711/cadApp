//! Timing helpers for the `FIRST_PRESENT_MS` measurement.

use std::sync::atomic::{AtomicU8, Ordering};

/// Wall-clock milliseconds since the Unix epoch.
pub fn now_unix_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Prints `FIRST_PRESENT_MS` once both halves of the window are on screen (ADR 0010): the shell,
/// which GPUI presents, and the viewport, which the render thread presents.
pub struct FirstPresent {
    start_ms: f64,
    seen: AtomicU8,
}

impl FirstPresent {
    const SHELL: u8 = 1;
    const VIEWPORT: u8 = 2;

    /// `start_ms` is when the process started.
    pub fn new(start_ms: f64) -> Self {
        Self {
            start_ms,
            seen: AtomicU8::new(0),
        }
    }

    /// The shell's first frame is on screen.
    pub fn shell(&self) {
        self.report(Self::SHELL);
    }

    /// The viewport's first frame is on screen.
    pub fn viewport(&self) {
        self.report(Self::VIEWPORT);
    }

    /// Records `half`; true for the call that completes the pair.
    fn mark(&self, half: u8) -> bool {
        let before = self.seen.fetch_or(half, Ordering::Relaxed);
        before | half == Self::SHELL | Self::VIEWPORT && before != Self::SHELL | Self::VIEWPORT
    }

    fn report(&self, half: u8) {
        if self.mark(half) {
            println!("FIRST_PRESENT_MS={:.1}", now_unix_ms() - self.start_ms);
        }
    }
}

/// Process start time (milliseconds since the Unix epoch) from the kernel, so `FIRST_PRESENT_MS`
/// includes dynamic-loader time before `main`. Falls back to "now" if the query fails.
#[allow(clippy::cast_precision_loss)]
pub fn process_start_unix_ms() -> f64 {
    // SAFETY: `proc_bsdinfo` is plain old data, so the all-zero pattern is a valid value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = i32::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).unwrap_or(i32::MAX);
    // SAFETY: `proc_pidinfo` writes at most `size` bytes through the pointer, which refers to a
    // live, correctly sized and aligned `proc_bsdinfo`.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::from_mut(&mut info).cast(),
            size,
        )
    };
    if written == size {
        info.pbi_start_tvsec as f64 * 1000.0 + info.pbi_start_tvusec as f64 / 1000.0
    } else {
        now_unix_ms()
    }
}

#[cfg(test)]
mod tests {
    use super::FirstPresent;

    #[test]
    fn the_second_half_completes_the_pair_once_in_either_order() {
        for (a, b) in [
            (FirstPresent::SHELL, FirstPresent::VIEWPORT),
            (FirstPresent::VIEWPORT, FirstPresent::SHELL),
        ] {
            let first = FirstPresent::new(0.0);
            assert!(!first.mark(a));
            assert!(!first.mark(a), "the same half twice");
            assert!(first.mark(b));
            assert!(!first.mark(a) && !first.mark(b), "reported once");
        }
    }
}
