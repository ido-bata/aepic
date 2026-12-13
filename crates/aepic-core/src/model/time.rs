//! `A_Time` / `A_Ratio` conversions. Public API speaks seconds (`f64`)
//! and frames-per-second (`f64`); the FFI boundary uses AE's units.

use aepic_sys::{A_Ratio, A_Time};

/// Convert seconds to `A_Time` (ticks at `A_Time::scale` per second).
///
/// `A_Time.value` is `i32`, so the scale trades precision for range:
/// 10 kHz gives 0.1 ms resolution and covers ~2.5 days of time, far
/// beyond any realistic comp duration.
pub(crate) fn seconds_to_time(seconds: f64) -> A_Time {
    const SCALE: i64 = 10_000;
    A_Time {
        value: (seconds * SCALE as f64).round() as i32,
        scale: SCALE as u32,
    }
}

/// Convert `A_Time` to seconds.
pub(crate) fn time_to_seconds(t: &A_Time) -> f64 {
    if t.scale == 0 {
        return 0.0;
    }
    t.value as f64 / t.scale as f64
}

/// `fps` as an `A_Ratio` (num/den reduced).
pub(crate) fn ratio(fps: f64) -> A_Ratio {
    // Common rates are integers or simple fractions; use a fixed den.
    const DEN: u32 = 1000;
    A_Ratio {
        num: (fps * DEN as f64).round() as i32,
        den: DEN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_roundtrip() {
        for secs in [0.0, 1.0, 10.5, 0.033_366_7, 3600.25] {
            let t = seconds_to_time(secs);
            assert!((time_to_seconds(&t) - secs).abs() < 1e-4, "{secs}");
        }
    }

    #[test]
    fn zero_scale_is_zero_seconds() {
        let t = A_Time {
            value: 42,
            scale: 0,
        };
        assert_eq!(time_to_seconds(&t), 0.0);
    }

    #[test]
    fn ratio_preserves_fps() {
        let r = ratio(30.0);
        assert_eq!(r.num as f64 / r.den as f64, 30.0);
        let r = ratio(29.97);
        assert!((r.num as f64 / r.den as f64 - 29.97).abs() < 0.001);
    }
}
