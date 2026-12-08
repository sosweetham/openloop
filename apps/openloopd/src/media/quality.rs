//! How good a movie's pictures are sent (docs/ARCHITECTURE.md § Media): the rungs, their rates,
//! and Auto, which moves a movie down a rung when the link, the headset or the Mac cannot keep
//! up and back up once there is room. Pure, so its rules are tested on the host.

use openloop_protocol::{MediaHealth, QualityReason, Resolution, StreamQuality};
use openloop_stream::link::Route;

/// From best to worst.
pub const RUNGS: [Resolution; 5] = [
    Resolution::Original,
    Resolution::P2160,
    Resolution::P1440,
    Resolution::P1080,
    Resolution::P720,
];

/// The widest a rung's pictures are; `None` for the file's own.
pub fn width(rung: Resolution) -> Option<u32> {
    match rung {
        Resolution::P2160 => Some(3840),
        Resolution::P1440 => Some(2560),
        Resolution::P1080 => Some(1920),
        Resolution::P720 => Some(1280),
        _ => None,
    }
}

/// What a rung is encoded at: HEVC 10-bit for HDR kept, else H.264; at most `max_kbps` when set.
pub fn rate_kbps(rung: Resolution, hevc: bool, max_kbps: u32) -> u32 {
    let rate = match (rung, hevc) {
        (Resolution::P1440, true) => 20_000,
        (Resolution::P1440, false) => 30_000,
        (Resolution::P1080, true) => 12_000,
        (Resolution::P1080, false) => 16_000,
        (Resolution::P720, true) => 6_000,
        (Resolution::P720, false) => 8_000,
        (_, true) => 40_000,
        (_, false) => 60_000,
    };
    if max_kbps > 0 {
        rate.min(max_kbps)
    } else {
        rate
    }
}

/// The rungs a movie `source_width` across can be sent at: its own, and every narrower one.
pub fn ladder(source_width: u32) -> Vec<Resolution> {
    RUNGS
        .into_iter()
        .filter(|&r| width(r).is_none_or(|w| w < source_width))
        .collect()
}

/// What the link is taken to carry until it has been measured, kb/s.
pub fn link_prior_kbps(route: Option<Route>) -> u32 {
    match route {
        Some(Route::UsbNetwork) => 300_000,
        Some(Route::Adb) => 80_000,
        Some(Route::Wifi) | None => 120_000,
    }
}

/// Windows of this many health reports are judged at once.
const WINDOW_REPORTS: u32 = 4;
/// Bad windows in a row before going down one rung.
const BAD_WINDOWS: u32 = 2;
/// Without a bad window this long, a rung up is tried.
const UP_AFTER_MS: i64 = 30_000;
/// An upgrade that goes bad this soon is undone.
const UPGRADE_TRIAL_MS: i64 = 20_000;
/// A rung an upgrade failed at is not tried again for this long, doubling each time up to
/// [`MOST_BACKOFF_MS`].
const FIRST_BACKOFF_MS: i64 = 5 * 60_000;
const MOST_BACKOFF_MS: i64 = 40 * 60_000;
/// No switch this soon after a start, seek or switch, nor this soon after the last switch.
const SETTLE_MS: i64 = 10_000;
const BETWEEN_SWITCHES_MS: i64 = 15_000;
/// The headset holds less than this of the movie: the link falls behind.
const LOW_BUFFER_MS: i32 = 250;
const EMPTY_BUFFER_MS: i32 = 100;

/// One second of a movie's stream, as the headset reported it and the Mac saw its sending.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub health: MediaHealth,
    /// Kb/s the link took while sends waited on it, if they waited long enough to tell.
    pub link_kbps: Option<u32>,
    /// What was sent, kb/s.
    pub sent_kbps: u32,
    /// The Mac converted slower than the movie plays.
    pub mac_behind: bool,
}

/// How a window went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Good,
    Bad(QualityReason),
    /// Bad enough to go down two rungs at once.
    Severe(QualityReason),
}

/// The rung a movie is sent at, and Auto's rules for moving it.
#[derive(Clone, Debug)]
pub struct Auto {
    asked: StreamQuality,
    source_width: u32,
    ladder: Vec<Resolution>,
    /// Index into `ladder`.
    at: usize,
    /// The rate of the file's own pictures, kb/s: its peak once measured, else twice its
    /// average.
    original_kbps: u32,
    hevc: bool,
    link_kbps: f64,
    window: Window,
    bad_in_a_row: u32,
    /// When the last bad window ended, or play settled.
    good_since_ms: i64,
    settled_at_ms: i64,
    switched_at_ms: Option<i64>,
    /// An upgrade on trial: the rung it came from and when.
    trial: Option<(usize, i64)>,
    /// Per ladder rung: not tried before this time, and the wait the next failure gets.
    blocked: Vec<(i64, i64)>,
    reason: QualityReason,
}

#[derive(Clone, Copy, Debug, Default)]
struct Window {
    reports: u32,
    decoded: u32,
    passed_late: u32,
    starved: u32,
    buffered_min_ms: Option<i32>,
    link_slow: bool,
    mac_behind: bool,
    thermal: u8,
}

impl Window {
    fn add(&mut self, s: &Sample, rate_kbps: u32) {
        let h = &s.health;
        self.reports += 1;
        self.decoded += h.decoded;
        self.passed_late += h.passed + h.late;
        self.starved += h.starved;
        self.buffered_min_ms = Some(
            self.buffered_min_ms
                .map_or(h.buffered_ms, |b| b.min(h.buffered_ms)),
        );
        self.link_slow |= s.link_kbps.is_some_and(|k| k < rate_kbps);
        self.mac_behind |= s.mac_behind;
        self.thermal = self.thermal.max(h.thermal_status);
    }

    fn verdict(&self) -> Verdict {
        let share = |n: u32| f64::from(n) / f64::from(self.decoded.max(1));
        let buffered = self.buffered_min_ms.unwrap_or(i32::MAX);
        if share(self.passed_late) > 0.20 {
            return Verdict::Severe(QualityReason::HeadsetBehind);
        }
        if buffered < EMPTY_BUFFER_MS {
            return Verdict::Severe(if self.mac_behind {
                QualityReason::MacBehind
            } else {
                QualityReason::LinkSlow
            });
        }
        if share(self.passed_late) > 0.05
            || self.starved > WINDOW_REPORTS
            || (3..u8::MAX).contains(&self.thermal)
        {
            return Verdict::Bad(QualityReason::HeadsetBehind);
        }
        if self.mac_behind {
            return Verdict::Bad(QualityReason::MacBehind);
        }
        if buffered < LOW_BUFFER_MS || self.link_slow {
            return Verdict::Bad(QualityReason::LinkSlow);
        }
        Verdict::Good
    }
}

impl Auto {
    /// For a movie `source_width` across whose own pictures average `average_kbps`; `hevc` when
    /// its transcodes keep HDR.
    pub fn new(
        asked: StreamQuality,
        source_width: u32,
        average_kbps: u32,
        hevc: bool,
        link_prior_kbps: u32,
        now_ms: i64,
    ) -> Self {
        let ladder = ladder(source_width);
        let mut auto = Self {
            asked,
            source_width,
            at: 0,
            blocked: vec![(i64::MIN, FIRST_BACKOFF_MS); ladder.len()],
            ladder,
            original_kbps: average_kbps.saturating_mul(2),
            hevc,
            link_kbps: f64::from(link_prior_kbps),
            window: Window::default(),
            bad_in_a_row: 0,
            good_since_ms: now_ms,
            settled_at_ms: now_ms,
            switched_at_ms: None,
            trial: None,
            reason: QualityReason::Chosen,
        };
        auto.at = auto.starting_rung();
        auto
    }

    pub fn asked(&self) -> StreamQuality {
        self.asked
    }

    pub fn rung(&self) -> Resolution {
        self.ladder[self.at]
    }

    /// Why the rung is what it is.
    pub fn reason(&self) -> QualityReason {
        self.reason
    }

    pub fn is_auto(&self) -> bool {
        self.asked.resolution == Resolution::Auto
    }

    /// What a rung is expected to take, kb/s.
    pub fn rate_of(&self, rung: Resolution) -> u32 {
        match rung {
            Resolution::Original => match self.asked.max_kbps {
                0 => self.original_kbps,
                cap => self.original_kbps.min(cap),
            },
            rung => rate_kbps(rung, self.hevc, self.asked.max_kbps),
        }
    }

    /// The file's own rate measured over a stretch of it, kb/s.
    pub fn measured_original(&mut self, peak_kbps: u32) {
        if peak_kbps > 0 {
            self.original_kbps = peak_kbps;
        }
    }

    /// The best rung the link is expected to carry, or the one asked for.
    fn starting_rung(&self) -> usize {
        if !self.is_auto() {
            return self.fixed_index(self.asked.resolution);
        }
        (0..self.ladder.len())
            .find(|&i| f64::from(self.rate_of(self.ladder[i])) <= 0.7 * self.link_kbps)
            .unwrap_or(self.ladder.len() - 1)
    }

    /// The ladder's rung for a fixed choice: that rung, the file's own when it is no wider than
    /// the rung, else the nearest narrower one the source has.
    fn fixed_index(&self, asked: Resolution) -> usize {
        if width(asked).is_some_and(|w| w >= self.source_width) {
            return 0;
        }
        let want = RUNGS.iter().position(|&r| r == asked).unwrap_or(0);
        self.ladder
            .iter()
            .position(|r| RUNGS.iter().position(|x| x == r).unwrap_or(0) >= want)
            .unwrap_or(self.ladder.len() - 1)
    }

    /// The wearer asked for `quality`: the rung it starts at, from now.
    pub fn ask(&mut self, quality: StreamQuality, now_ms: i64) -> Resolution {
        self.asked = quality;
        self.at = self.starting_rung();
        self.blocked
            .iter_mut()
            .for_each(|b| *b = (i64::MIN, FIRST_BACKOFF_MS));
        self.trial = None;
        self.reason = QualityReason::Chosen;
        self.moved(now_ms);
        self.rung()
    }

    /// A start, seek or switch happened: the windows before it say nothing of what follows.
    pub fn moved(&mut self, now_ms: i64) {
        self.window = Window::default();
        self.bad_in_a_row = 0;
        self.settled_at_ms = now_ms;
        self.good_since_ms = now_ms;
    }

    /// Takes in a second of the stream; a rung to switch to, and why, when Auto moves.
    pub fn observe(&mut self, now_ms: i64, sample: &Sample) -> Option<(Resolution, QualityReason)> {
        self.learn_link(sample);
        self.window.add(sample, self.rate_of(self.rung()));
        if self.window.reports < WINDOW_REPORTS {
            return None;
        }
        let verdict = self.window.verdict();
        self.window = Window::default();
        if !self.is_auto() {
            return None;
        }
        let settled = now_ms - self.settled_at_ms >= SETTLE_MS
            && self
                .switched_at_ms
                .is_none_or(|at| now_ms - at >= BETWEEN_SWITCHES_MS);
        match verdict {
            Verdict::Good => {
                self.bad_in_a_row = 0;
                if let Some((_, since)) = self.trial
                    && now_ms - since >= UPGRADE_TRIAL_MS
                {
                    self.trial = None;
                }
                let up = self.at.checked_sub(1)?;
                let headroom = f64::from(self.rate_of(self.ladder[up])) <= 0.6 * self.link_kbps;
                let passed = sample.health.passed * 100 < sample.health.decoded.max(1);
                if settled
                    && now_ms - self.good_since_ms >= UP_AFTER_MS
                    && headroom
                    && passed
                    && now_ms >= self.blocked[up].0
                {
                    self.trial = Some((self.at, now_ms));
                    return Some(self.switch(up, QualityReason::Recovered, now_ms));
                }
                None
            }
            Verdict::Bad(reason) | Verdict::Severe(reason) => {
                self.bad_in_a_row += 1;
                self.good_since_ms = now_ms;
                if let Some((from, since)) = self.trial.take()
                    && now_ms - since < UPGRADE_TRIAL_MS
                {
                    let (_, wait) = self.blocked[self.at];
                    self.blocked[self.at] = (now_ms + wait, (wait * 2).min(MOST_BACKOFF_MS));
                    return Some(self.switch(from, reason, now_ms));
                }
                let severe = matches!(verdict, Verdict::Severe(_));
                let last = self.ladder.len() - 1;
                if !settled || self.at == last || !(severe || self.bad_in_a_row >= BAD_WINDOWS) {
                    return None;
                }
                let steps = if severe { 2 } else { 1 };
                Some(self.switch((self.at + steps).min(last), reason, now_ms))
            }
        }
    }

    fn switch(
        &mut self,
        to: usize,
        reason: QualityReason,
        now_ms: i64,
    ) -> (Resolution, QualityReason) {
        self.at = to;
        self.reason = reason;
        self.switched_at_ms = Some(now_ms);
        self.moved(now_ms);
        (self.rung(), reason)
    }

    fn learn_link(&mut self, sample: &Sample) {
        match sample.link_kbps {
            Some(measured) => self.link_kbps = 0.5 * self.link_kbps + 0.5 * f64::from(measured),
            None => self.link_kbps = self.link_kbps.max(f64::from(sample.sent_kbps)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto() -> Auto {
        Auto::new(StreamQuality::default(), 3840, 23_000, true, 300_000, 0)
    }

    fn sample(passed: u32, buffered_ms: i32) -> Sample {
        Sample {
            health: MediaHealth {
                decoded: 24,
                shown: 24 - passed,
                passed,
                buffered_ms,
                ..MediaHealth::default()
            },
            sent_kbps: 20_000,
            ..Sample::default()
        }
    }

    /// Feeds one report a second from `from_s` for `seconds`; the switches, with their second.
    fn run(
        auto: &mut Auto,
        from_s: i64,
        seconds: i64,
        each: impl Fn(i64) -> Sample,
    ) -> Vec<(i64, Resolution, QualityReason)> {
        (from_s..from_s + seconds)
            .filter_map(|s| {
                auto.observe(s * 1000, &each(s))
                    .map(|(rung, reason)| (s, rung, reason))
            })
            .collect()
    }

    #[test]
    fn rungs_keep_their_widths_and_rates() {
        assert_eq!(
            ladder(3840),
            [
                Resolution::Original,
                Resolution::P1440,
                Resolution::P1080,
                Resolution::P720
            ]
        );
        assert_eq!(ladder(7680).len(), 5);
        assert_eq!(ladder(1920), [Resolution::Original, Resolution::P720]);
        assert_eq!(rate_kbps(Resolution::P1080, true, 0), 12_000);
        assert_eq!(rate_kbps(Resolution::P2160, false, 0), 60_000);
        assert_eq!(rate_kbps(Resolution::P2160, true, 20_000), 20_000);
        assert_eq!(width(Resolution::P720), Some(1280));
    }

    #[test]
    fn auto_starts_at_the_best_rung_the_link_carries() {
        assert_eq!(auto().rung(), Resolution::Original);
        let slow = Auto::new(StreamQuality::default(), 3840, 23_000, true, 20_000, 0);
        assert_eq!(
            slow.rung(),
            Resolution::P1080,
            "12 Mb/s is within 0.7 of 20"
        );
        let capped = Auto::new(
            StreamQuality {
                resolution: Resolution::Auto,
                max_kbps: 10_000,
            },
            3840,
            23_000,
            true,
            300_000,
            0,
        );
        assert_eq!(capped.rung(), Resolution::Original, "the cap is the rate");
        assert_eq!(capped.rate_of(Resolution::Original), 10_000);
    }

    #[test]
    fn it_goes_down_after_two_bad_windows_and_two_rungs_when_severe() {
        let mut a = auto();
        let switches = run(&mut a, 0, 30, |_| sample(2, 600));
        assert_eq!(
            switches[0],
            (11, Resolution::P1440, QualityReason::HeadsetBehind),
            "windows end at 3, 7, 11 s; settled after 10 s"
        );
        let mut a = auto();
        let switches = run(&mut a, 0, 16, |_| sample(8, 600));
        assert_eq!(
            switches[0].1,
            Resolution::P1080,
            "a third passed: two rungs"
        );
        let mut a = auto();
        let switches = run(&mut a, 0, 16, |_| sample(0, 50));
        assert_eq!(
            switches[0].1..=switches[0].1,
            Resolution::P1080..=Resolution::P1080
        );
        assert_eq!(switches[0].2, QualityReason::LinkSlow);
    }

    #[test]
    fn it_goes_up_after_thirty_good_seconds_and_backs_off_a_failed_upgrade() {
        let mut a = Auto::new(StreamQuality::default(), 3840, 23_000, true, 300_000, 0);
        assert_eq!(
            run(&mut a, 0, 12, |_| sample(8, 600))[0].1,
            Resolution::P1080
        );
        let ups = run(&mut a, 12, 60, |_| sample(0, 600));
        assert_eq!(ups[0].1, Resolution::P1440);
        assert_eq!(ups[0].2, QualityReason::Recovered);
        assert!(ups[0].0 >= 12 + 30, "{ups:?}");
        let up_at = ups[0].0;
        let mut a2 = Auto::new(StreamQuality::default(), 3840, 23_000, true, 300_000, 0);
        run(&mut a2, 0, 12, |_| sample(8, 600));
        assert_eq!(run(&mut a2, 12, up_at - 11, |_| sample(0, 600)).len(), 1);
        // It goes bad at once: undone, and the rung is not tried again for five minutes.
        let back = run(&mut a2, up_at + 1, 8, |_| sample(3, 600));
        assert_eq!(back[0].1, Resolution::P1080, "{back:?}");
        let later = run(&mut a2, up_at + 9, 200, |_| sample(0, 600));
        assert!(later.is_empty(), "blocked: {later:?}");
        let much_later = run(&mut a2, up_at + 9 + 200, 200, |_| sample(0, 600));
        assert_eq!(
            much_later[0].1,
            Resolution::P1440,
            "tried again after the backoff"
        );
    }

    #[test]
    fn noise_that_alternates_does_not_switch() {
        let mut a = auto();
        let switches = run(&mut a, 0, 120, |s| {
            if (s / 4) % 2 == 0 {
                sample(2, 600)
            } else {
                sample(0, 600)
            }
        });
        assert!(switches.is_empty(), "{switches:?}");
    }

    #[test]
    fn a_fixed_choice_never_moves_and_an_undecodable_one_takes_the_nearest() {
        let fixed = StreamQuality {
            resolution: Resolution::P1440,
            max_kbps: 0,
        };
        let mut a = Auto::new(fixed, 3840, 23_000, true, 300_000, 0);
        assert_eq!(a.rung(), Resolution::P1440);
        assert!(run(&mut a, 0, 120, |_| sample(12, 20)).is_empty());
        let small = Auto::new(
            StreamQuality {
                resolution: Resolution::P2160,
                max_kbps: 0,
            },
            1920,
            8_000,
            false,
            300_000,
            0,
        );
        assert_eq!(
            small.rung(),
            Resolution::Original,
            "a 1080p film's 2160p is its own"
        );
        for (asked, rung) in [
            (Resolution::P2160, Resolution::Original),
            (Resolution::P1440, Resolution::P1440),
            (Resolution::P720, Resolution::P720),
        ] {
            let quality = StreamQuality {
                resolution: asked,
                max_kbps: 0,
            };
            let film = Auto::new(quality, 3840, 23_000, true, 300_000, 0);
            assert_eq!(film.rung(), rung, "{asked:?} of a 3840-wide film");
        }
        let hd = StreamQuality {
            resolution: Resolution::P1080,
            max_kbps: 0,
        };
        assert_eq!(
            Auto::new(hd, 1920, 8_000, false, 300_000, 0).rung(),
            Resolution::Original
        );
        let mut a = auto();
        assert_eq!(a.ask(fixed, 5_000), Resolution::P1440);
    }

    #[test]
    fn a_measured_slow_link_counts_against_the_rung() {
        let mut a = auto();
        let slow = |_| Sample {
            link_kbps: Some(15_000),
            ..sample(0, 600)
        };
        let switches = run(&mut a, 0, 30, slow);
        assert_eq!(switches[0].2, QualityReason::LinkSlow);
    }
}
