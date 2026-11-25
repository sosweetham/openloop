//! How long after its frame deadline an app's frame is really seen, learnt from the headset's own
//! lateness reports, and how far that moment is ahead of the tracking its poses were predicted from
//! (docs/ARCHITECTURE.md § Time).

use crate::headset::PIPELINE_LATENCY_NS;

/// The range the learnt latency stays in: a shorter one is no pipeline that encodes and decodes
/// video, and beyond the longer one a frame is late for reasons no prediction can absorb.
pub const MIN_DISPLAY_LATENCY_NS: i64 = 10_000_000;
pub const MAX_DISPLAY_LATENCY_NS: i64 = 150_000_000;
/// Share of a report's mean lateness folded in. A report covers the last second of frames, some
/// rendered with the latency before the last change, so a full step would overshoot.
const GAIN: f64 = 0.5;
/// Changes smaller than this are not worth republishing.
const STEP_NS: i64 = 1_000_000;

/// The latency `xrWaitFrame` adds to its deadline for the predicted display time. It starts at
/// [`PIPELINE_LATENCY_NS`] and follows the headset's `ClientStats::lateness_ms_mean`, the mean of
/// when each picture was first shown minus the display time it was rendered for, until frames are
/// shown, on average, at the time they were predicted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayLatency {
    latency_ns: i64,
}

impl Default for DisplayLatency {
    fn default() -> Self {
        Self {
            latency_ns: PIPELINE_LATENCY_NS,
        }
    }
}

impl DisplayLatency {
    pub fn latency_ns(&self) -> i64 {
        self.latency_ns
    }

    /// Folds in one report; true when the latency changed. A report that showed no frame says
    /// nothing about them.
    pub fn observe(&mut self, frames_displayed: u32, lateness_ms_mean: f32) -> bool {
        if frames_displayed == 0 || !lateness_ms_mean.is_finite() {
            return false;
        }
        let step = (f64::from(lateness_ms_mean) * 1e6 * GAIN) as i64;
        let next = self
            .latency_ns
            .saturating_add(step)
            .clamp(MIN_DISPLAY_LATENCY_NS, MAX_DISPLAY_LATENCY_NS);
        if (next - self.latency_ns).abs() < STEP_NS {
            return false;
        }
        self.latency_ns = next;
        true
    }
}

/// How far the moment a frame is seen lies ahead of the newest tracking sample its poses were
/// extrapolated from: the frame's display latency after its deadline, what the headset still
/// reports it late by, and how old that sample's time is when the frame starts (`now - sample`,
/// negative while the sample is itself a prediction ahead of now). An app that judges motion
/// against what was on screen can be this far behind the player. Never negative.
pub fn pose_lag_ns(display_latency_ns: i64, lateness_ns: i64, sample_age_ns: i64) -> i64 {
    display_latency_ns
        .saturating_add(lateness_ns)
        .saturating_add(sample_age_ns)
        .max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A headset that shows every frame `actual_ns` after its deadline, whatever was predicted.
    fn report(latency: &DisplayLatency, actual_ns: i64) -> f32 {
        ((actual_ns - latency.latency_ns()) as f64 / 1e6) as f32
    }

    #[test]
    fn it_starts_at_the_pipeline_latency() {
        assert_eq!(DisplayLatency::default().latency_ns(), PIPELINE_LATENCY_NS);
    }

    #[test]
    fn it_settles_on_the_latency_the_headset_measures() {
        let actual = 64_000_000;
        let mut latency = DisplayLatency::default();
        for _ in 0..20 {
            let lateness = report(&latency, actual);
            latency.observe(90, lateness);
        }
        assert!(
            (latency.latency_ns() - actual).abs() < 2 * STEP_NS,
            "{latency:?}"
        );
        assert!(!latency.observe(90, report(&latency, actual)));
    }

    #[test]
    fn early_frames_bring_it_down_but_not_below_the_floor() {
        let mut latency = DisplayLatency::default();
        for _ in 0..40 {
            let lateness = report(&latency, 25_000_000);
            latency.observe(90, lateness);
        }
        assert!((latency.latency_ns() - 25_000_000).abs() < 2 * STEP_NS);
        for _ in 0..40 {
            latency.observe(90, -500.0);
        }
        assert_eq!(latency.latency_ns(), MIN_DISPLAY_LATENCY_NS);
    }

    #[test]
    fn it_never_exceeds_the_ceiling() {
        let mut latency = DisplayLatency::default();
        for _ in 0..40 {
            latency.observe(90, 1_000.0);
        }
        assert_eq!(latency.latency_ns(), MAX_DISPLAY_LATENCY_NS);
    }

    #[test]
    fn a_report_without_frames_or_numbers_changes_nothing() {
        let mut latency = DisplayLatency::default();
        assert!(!latency.observe(0, 30.0));
        assert!(!latency.observe(90, f32::NAN));
        assert!(!latency.observe(90, 0.5));
        assert_eq!(latency, DisplayLatency::default());
    }

    #[test]
    fn the_pose_lag_adds_up_and_is_never_negative() {
        assert_eq!(pose_lag_ns(64_000_000, 0, -7_000_000), 57_000_000);
        assert_eq!(pose_lag_ns(40_000_000, 24_000_000, 5_000_000), 69_000_000);
        assert_eq!(pose_lag_ns(10_000_000, -30_000_000, 0), 0);
    }
}
