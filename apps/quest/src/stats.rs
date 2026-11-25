//! What only the headset can count, sent to the Mac as `ClientStats` about once a second
//! (docs/ARCHITECTURE.md § Telemetry). The render, decoder and network threads only bump the
//! relaxed atomics in [`Counters`]; the stats thread takes them and sends.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};

use openloop_protocol::{ClientStats, ClientTime};

/// The count, mean and maximum of signed durations recorded since the last take.
pub struct Window {
    count: AtomicU64,
    sum_ns: AtomicI64,
    max_ns: AtomicI64,
}

impl Default for Window {
    fn default() -> Self {
        Window {
            count: AtomicU64::new(0),
            sum_ns: AtomicI64::new(0),
            max_ns: AtomicI64::new(i64::MIN),
        }
    }
}

impl Window {
    pub fn record(&self, ns: i64) {
        self.count.fetch_add(1, Relaxed);
        self.sum_ns.fetch_add(ns, Relaxed);
        self.max_ns.fetch_max(ns, Relaxed);
    }

    /// Mean and maximum in milliseconds, zeros when nothing was recorded.
    fn take(&self) -> (f32, f32) {
        let count = self.count.swap(0, Relaxed);
        let sum = self.sum_ns.swap(0, Relaxed);
        let max = self.max_ns.swap(i64::MIN, Relaxed);
        if count == 0 {
            return (0.0, 0.0);
        }
        let ms = |ns: f64| (ns / 1e6) as f32;
        (ms(sum as f64 / count as f64), ms(max as f64))
    }
}

#[derive(Default)]
pub struct Counters {
    pub frames_received: AtomicU64,
    pub bytes_received: AtomicU64,
    pub frames_decoded: AtomicU64,
    pub frames_skipped: AtomicU64,
    pub frames_displayed: AtomicU64,
    pub frames_late: AtomicU64,
    /// From queueing an access unit to its decoded picture.
    pub decode: Window,
    /// Display time of the frame that first showed a picture minus the time it was meant for.
    pub lateness: Window,
    pub decode_queue_max: AtomicU64,
    pub render_frames: AtomicU64,
    pub frames_missed: AtomicU64,
    /// The latest `predictedDisplayPeriod`.
    pub display_period_ns: AtomicI64,
    pub frame_interval: Window,
}

impl Counters {
    pub fn add(counter: &AtomicU64, n: u64) {
        counter.fetch_add(n, Relaxed);
    }

    /// One display frame, predicted for `display_ns` with `period_ns` between frames, after the
    /// one predicted for `previous_ns`.
    pub fn display_frame(&self, display_ns: i64, period_ns: i64, previous_ns: Option<i64>) {
        Self::add(&self.render_frames, 1);
        self.display_period_ns.store(period_ns, Relaxed);
        if let Some(previous) = previous_ns {
            let interval = display_ns - previous;
            self.frame_interval.record(interval);
            if interval * 2 > period_ns * 3 {
                Self::add(&self.frames_missed, 1);
            }
        }
    }

    /// A picture first shown in the display frame predicted for `shown_ns`, rendered for
    /// `meant_ns`.
    pub fn displayed(&self, shown_ns: i64, meant_ns: i64) {
        Self::add(&self.frames_displayed, 1);
        let lateness = shown_ns - meant_ns;
        self.lateness.record(lateness);
        if lateness * 2 > self.display_period_ns.load(Relaxed) {
            Self::add(&self.frames_late, 1);
        }
    }
}

/// The audio player's running totals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioTotals {
    pub packets: u64,
    pub late: u64,
    pub lost: u64,
    pub dropouts: u64,
    pub underruns: u64,
    pub buffered_ns: i64,
}

/// The device's state, [`ClientStats::UNKNOWN`] where it cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    pub battery_percent: u8,
    pub charging: u8,
    pub thermal_status: u8,
}

impl Default for Device {
    fn default() -> Self {
        Device {
            battery_percent: ClientStats::UNKNOWN,
            charging: ClientStats::UNKNOWN,
            thermal_status: ClientStats::UNKNOWN,
        }
    }
}

/// Builds each report from what was counted since the one before.
#[derive(Default)]
pub struct Reporter {
    last_ns: Option<i64>,
    audio: AudioTotals,
}

fn take(counter: &AtomicU64) -> u32 {
    counter.swap(0, Relaxed).min(u64::from(u32::MAX)) as u32
}

impl Reporter {
    /// The report for the interval ending at `now_ns`; `route` is 0 for none, 1 for adb and 2
    /// for USB networking.
    pub fn report(
        &mut self,
        now_ns: i64,
        counters: &Counters,
        audio: AudioTotals,
        device: Device,
        route: u8,
    ) -> ClientStats {
        let interval_ns = self.last_ns.map_or(0, |last| now_ns - last);
        self.last_ns = Some(now_ns);
        let delta =
            |now: u64, before: u64| now.saturating_sub(before).min(u64::from(u32::MAX)) as u32;
        let before = std::mem::replace(&mut self.audio, audio);
        let (decode_ms_mean, decode_ms_max) = counters.decode.take();
        let (lateness_ms_mean, lateness_ms_max) = counters.lateness.take();
        let (frame_interval_ms_mean, frame_interval_ms_max) = counters.frame_interval.take();
        ClientStats {
            at: ClientTime(now_ns),
            interval_ns,
            frames_received: take(&counters.frames_received),
            frames_decoded: take(&counters.frames_decoded),
            frames_displayed: take(&counters.frames_displayed),
            frames_skipped: take(&counters.frames_skipped),
            frames_late: take(&counters.frames_late),
            decode_ms_mean,
            decode_ms_max,
            lateness_ms_mean,
            lateness_ms_max,
            decode_queue_max: take(&counters.decode_queue_max),
            bytes_received: counters.bytes_received.swap(0, Relaxed),
            render_frames: take(&counters.render_frames),
            display_period_ms: (counters.display_period_ns.load(Relaxed) as f64 / 1e6) as f32,
            frame_interval_ms_mean,
            frame_interval_ms_max,
            frames_missed: take(&counters.frames_missed),
            audio_packets: delta(audio.packets, before.packets),
            audio_late: delta(audio.late, before.late),
            audio_lost: delta(audio.lost, before.lost),
            audio_dropouts: delta(audio.dropouts, before.dropouts),
            audio_underruns: delta(audio.underruns, before.underruns),
            audio_buffered_ms: (audio.buffered_ns as f64 / 1e6) as f32,
            battery_percent: device.battery_percent,
            charging: device.charging,
            thermal_status: device.thermal_status,
            route,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_report_covers_what_was_counted_since_the_last() {
        let counters = Counters::default();
        let mut reporter = Reporter::default();
        let first = reporter.report(
            1_000,
            &counters,
            AudioTotals::default(),
            Device::default(),
            0,
        );
        assert_eq!(first.interval_ns, 0, "the first report has no interval");
        assert_eq!(first.battery_percent, ClientStats::UNKNOWN);

        Counters::add(&counters.frames_received, 3);
        counters.decode.record(2_000_000);
        counters.decode.record(4_000_000);
        counters.display_frame(100_000_000, 11_000_000, None);
        counters.display_frame(111_000_000, 11_000_000, Some(100_000_000));
        counters.display_frame(133_000_000, 11_000_000, Some(111_000_000));
        counters.displayed(133_000_000, 120_000_000);
        counters.displayed(133_000_000, 140_000_000);
        let audio = AudioTotals {
            packets: 200,
            underruns: 2,
            buffered_ns: 40_000_000,
            ..AudioTotals::default()
        };
        let device = Device {
            battery_percent: 77,
            charging: 1,
            thermal_status: 0,
        };
        let report = reporter.report(1_001_000, &counters, audio, device, 2);
        assert_eq!(report.interval_ns, 1_000_000);
        assert_eq!(report.frames_received, 3);
        assert_eq!((report.decode_ms_mean, report.decode_ms_max), (3.0, 4.0));
        assert_eq!(report.render_frames, 3);
        assert_eq!(report.frames_missed, 1, "the 22 ms step skipped a frame");
        assert_eq!(report.frame_interval_ms_max, 22.0);
        assert_eq!(report.display_period_ms, 11.0);
        assert_eq!(report.frames_displayed, 2);
        assert_eq!(report.frames_late, 1, "13 ms late is over half a period");
        assert_eq!(report.lateness_ms_max, 13.0);
        assert_eq!(report.lateness_ms_mean, 3.0);
        assert_eq!((report.audio_packets, report.audio_underruns), (200, 2));
        assert_eq!(report.audio_buffered_ms, 40.0);
        assert_eq!((report.battery_percent, report.route), (77, 2));

        let next = reporter.report(2_001_000, &counters, audio, device, 2);
        assert_eq!(next.frames_received, 0);
        assert_eq!(next.audio_packets, 0, "totals become deltas");
        assert_eq!((next.decode_ms_mean, next.decode_ms_max), (0.0, 0.0));
    }

    #[test]
    fn an_early_picture_has_negative_lateness() {
        let counters = Counters::default();
        counters.display_period_ns.store(11_000_000, Relaxed);
        counters.displayed(100_000_000, 105_000_000);
        let (mean, max) = counters.lateness.take();
        assert_eq!((mean, max), (-5.0, -5.0));
        assert_eq!(counters.frames_late.load(Relaxed), 0);
    }
}
