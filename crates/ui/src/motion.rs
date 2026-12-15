//! Motion durations under Reduce Motion (design-system.md section 7).
//!
//! The rule: with Reduce Motion on, **every** animation, fades included, is instant (duration 0).
//! The flag itself is GPUI's `App::reduce_motion`, which `cad-app` sets from the OS setting (or a
//! test hook); every animation in `cad-ui` takes its duration from [`App::motion_ms`] so no
//! component can forget the rule.

use crate::tokens::{MOTION_BASE_MS, MOTION_FAST_MS, MOTION_SLOW_MS};
use gpui::App;
use std::time::Duration;

/// The duration to animate for: `base_ms` normally, 0 (instant) under Reduce Motion.
#[must_use]
pub const fn duration_ms(base_ms: u32, reduce_motion: bool) -> u32 {
    if reduce_motion { 0 } else { base_ms }
}

/// [`duration_ms`] as a `Duration`.
#[must_use]
pub const fn duration(base_ms: u32, reduce_motion: bool) -> Duration {
    Duration::from_millis(duration_ms(base_ms, reduce_motion) as u64)
}

/// Reads Reduce Motion from the app, so a component asks one question.
pub trait MotionExt {
    /// Whether Reduce Motion is on.
    fn reduce_motion_on(&self) -> bool;

    /// `base_ms` or 0 under Reduce Motion.
    fn motion_ms(&self, base_ms: u32) -> u32 {
        duration_ms(base_ms, self.reduce_motion_on())
    }

    /// `motion.fast`, `motion.base`, `motion.slow` as durations.
    fn motion_fast(&self) -> Duration {
        duration(MOTION_FAST_MS, self.reduce_motion_on())
    }
    /// See [`MotionExt::motion_fast`].
    fn motion_base(&self) -> Duration {
        duration(MOTION_BASE_MS, self.reduce_motion_on())
    }
    /// See [`MotionExt::motion_fast`].
    fn motion_slow(&self) -> Duration {
        duration(MOTION_SLOW_MS, self.reduce_motion_on())
    }
}

impl MotionExt for App {
    fn reduce_motion_on(&self) -> bool {
        self.reduce_motion()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::MOTION;
    use gpui::TestAppContext;

    #[test]
    fn reduce_motion_makes_every_motion_token_instant() {
        for (name, ms) in MOTION {
            assert_eq!(duration_ms(*ms, false), *ms, "{name} unchanged");
            assert_eq!(duration_ms(*ms, true), 0, "{name} instant");
            assert_eq!(duration(*ms, true), Duration::ZERO, "{name} instant");
        }
    }

    #[gpui::test]
    fn the_app_flag_drives_the_durations(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_reduce_motion(false);
            assert_eq!(cx.motion_fast(), Duration::from_millis(120));
            assert_eq!(cx.motion_base(), Duration::from_millis(180));
            assert_eq!(cx.motion_slow(), Duration::from_millis(250));
            cx.set_reduce_motion(true);
            assert_eq!(cx.motion_fast(), Duration::ZERO);
            assert_eq!(cx.motion_base(), Duration::ZERO);
            assert_eq!(cx.motion_slow(), Duration::ZERO);
            assert_eq!(cx.motion_ms(999), 0);
        });
    }
}
