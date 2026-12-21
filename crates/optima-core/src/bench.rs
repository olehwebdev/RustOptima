//! Benchmark statistics from a frame-time capture (milliseconds per frame,
//! as produced by PresentMon). Pure functions, so they are easy to test.

use serde::Serialize;

/// A frame slower than this counts as a stutter.
pub const STUTTER_MS: f64 = 50.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameStats {
    pub frames: usize,
    pub avg_fps: f64,
    /// Average FPS over the slowest 1% of frames.
    pub low_1_fps: f64,
    /// Average FPS over the slowest 0.1% of frames.
    pub low_01_fps: f64,
    pub stutters: usize,
}

pub fn frame_stats(frame_times_ms: &[f64]) -> Option<FrameStats> {
    let mut sorted: Vec<f64> = frame_times_ms
        .iter()
        .copied()
        .filter(|t| t.is_finite() && *t > 0.0)
        .collect();
    if sorted.is_empty() {
        return None;
    }
    let total_ms: f64 = sorted.iter().sum();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let fps = |ms: f64| 1000.0 / ms;
    Some(FrameStats {
        frames: sorted.len(),
        avg_fps: fps(total_ms / sorted.len() as f64),
        low_1_fps: fps(slowest_mean(&sorted, 0.01)),
        low_01_fps: fps(slowest_mean(&sorted, 0.001)),
        stutters: sorted.iter().filter(|t| **t > STUTTER_MS).count(),
    })
}

/// Mean of the slowest `share` of an ascending slice (at least one frame).
fn slowest_mean(sorted: &[f64], share: f64) -> f64 {
    let n = ((share * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted[sorted.len() - n..].iter().sum::<f64>() / n as f64
}

/// Whether `after` beats `before` by more than the run-to-run noise band.
/// Auto-optimize keeps a change only when this is true.
pub fn is_real_gain(before: f64, after: f64, noise: f64) -> bool {
    after - before > noise.abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_frames() {
        let s = frame_stats(&[10.0; 1000]).unwrap();
        assert_eq!(s.frames, 1000);
        assert!((s.avg_fps - 100.0).abs() < 1e-9);
        assert!((s.low_1_fps - 100.0).abs() < 1e-9);
        assert_eq!(s.stutters, 0);
    }

    #[test]
    fn lows_and_stutters() {
        let mut t = vec![10.0; 990];
        t.extend([20.0; 9]);
        t.push(100.0);
        let s = frame_stats(&t).unwrap();
        // Slowest 10 frames: nine at 20 ms and one at 100 ms, 28 ms on average.
        assert!((s.low_1_fps - 1000.0 / 28.0).abs() < 1e-9);
        assert!((s.low_01_fps - 10.0).abs() < 1e-9);
        assert_eq!(s.stutters, 1);
        assert!(s.avg_fps < 100.0);
    }

    #[test]
    fn empty_or_invalid_input() {
        assert!(frame_stats(&[]).is_none());
        assert!(frame_stats(&[0.0, f64::NAN]).is_none());
    }

    #[test]
    fn noise_band() {
        assert!(!is_real_gain(71.0, 72.5, 2.0));
        assert!(is_real_gain(71.0, 74.0, 2.0));
    }
}
