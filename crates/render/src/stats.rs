//! Frame-time statistics.

/// Frame-rate summary over a window of continuous rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameStats {
    /// Frames in the window.
    pub frames: u64,
    /// Mean frames per second.
    pub fps: f32,
    /// Median frame interval, in milliseconds.
    pub p50_ms: f32,
    /// 95th-percentile frame interval, in milliseconds.
    pub p95_ms: f32,
    /// Slowest frame interval, in milliseconds.
    pub max_ms: f32,
}

impl FrameStats {
    /// Summarise frame intervals given in milliseconds.
    #[must_use]
    pub fn from_intervals(intervals_ms: &[f32]) -> Self {
        let finite: Vec<f32> = intervals_ms
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .collect();
        if finite.is_empty() {
            return Self::default();
        }
        let mut sorted = finite.clone();
        sorted.sort_by(f32::total_cmp);
        #[allow(clippy::cast_precision_loss)]
        let mean = finite.iter().sum::<f32>() / finite.len() as f32;
        let pick = |q: f32| {
            #[allow(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss
            )]
            let i = ((sorted.len() - 1) as f32 * q) as usize;
            sorted.get(i).copied().unwrap_or(0.0)
        };
        Self {
            frames: finite.len() as u64,
            fps: if mean > 0.0 { 1000.0 / mean } else { 0.0 },
            p50_ms: pick(0.5),
            p95_ms: pick(0.95),
            max_ms: sorted.last().copied().unwrap_or(0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_60_fps() {
        let s = FrameStats::from_intervals(&[16.667; 120]);
        assert_eq!(s.frames, 120);
        assert!((s.fps - 60.0).abs() < 0.1);
        assert!((s.p50_ms - 16.667).abs() < 1.0e-3);
    }

    #[test]
    fn empty_and_non_finite_are_safe() {
        assert_eq!(FrameStats::from_intervals(&[]), FrameStats::default());
        assert_eq!(
            FrameStats::from_intervals(&[f32::NAN, f32::INFINITY]),
            FrameStats::default()
        );
    }

    #[test]
    fn percentiles_order() {
        let v: Vec<f32> = (1..=100_u8).map(f32::from).collect();
        let s = FrameStats::from_intervals(&v);
        assert!(s.p50_ms < s.p95_ms && s.p95_ms <= s.max_ms);
    }
}
