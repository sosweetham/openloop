//! Turns what the hot paths counted, and what the headset state holds, into rows. Runs only on
//! the telemetry thread: the counters are read, never waited on, and the headset state's lock is
//! held only to copy a few fields, as the control API does.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use glam::{EulerRot, Quat};
use openloop_ipc::now_ns;
use openloop_protocol::{ClientStats, ControllerState, Pose, Tracking};
use openloop_stream::stats::{Taken, Window};
use openloop_stream::{Carried, Headset, Route, Traffic};

use super::catalog::{BODIES, HANDS, INPUT_FIELDS, POSE_FIELDS, Track, scalar};
use crate::daemon::Hub;
use crate::stage::Forwarded;

/// What `openloopd`'s own hot paths count, with relaxed atomics only.
#[derive(Default)]
pub struct Counters {
    pub video: VideoCounters,
    pub audio: AudioCounters,
    /// Tracking samples taken from the link.
    pub tracking_samples: AtomicU64,
    /// Keyframes the headset asked for.
    pub keyframe_requests: AtomicU64,
}

/// The access units of the session in front.
#[derive(Default)]
pub struct VideoCounters {
    pub submitted: AtomicU64,
    pub sent: AtomicU64,
    pub keyframes: AtomicU64,
    pub bytes: AtomicU64,
    pub stale: AtomicU64,
    pub awaiting_keyframe: AtomicU64,
    pub no_headset: AtomicU64,
    /// Frame indices the app's stream skipped.
    pub lost_before: AtomicU64,
    /// From the frame's start (its display time less the pipeline latency) to its encoded
    /// access unit.
    pub start_to_encoded: Window,
    /// Between successive encoded access units.
    pub interval: Window,
    /// From encoded to the forwarder picking the unit up.
    pub queued: Window,
    /// From picking it up to its last byte handed to the socket.
    pub send: Window,
    /// From sent to its display time.
    pub headroom: Window,
}

/// One access unit, as the forwarder saw it.
pub struct Unit {
    pub outcome: Forwarded,
    pub keyframe: bool,
    pub bytes: u32,
    pub display_mac_ns: i64,
    pub encoded_mac_ns: i64,
    pub start_mac_ns: i64,
    /// When the forwarder picked it up and when its send returned.
    pub forwarded_ns: i64,
    pub done_ns: i64,
    /// Frames the stream skipped just before it.
    pub gap: u64,
    /// Since the session's previous unit was encoded.
    pub interval_ns: Option<i64>,
}

impl VideoCounters {
    /// Counts a unit of the session in front; other sessions' units are not the headset's.
    pub fn unit(&self, unit: &Unit) {
        let add = |counter: &AtomicU64, n: u64| {
            counter.fetch_add(n, Ordering::Relaxed);
        };
        if matches!(unit.outcome, Forwarded::Background | Forwarded::NotRunning) {
            return;
        }
        add(&self.submitted, 1);
        add(&self.lost_before, unit.gap);
        self.start_to_encoded
            .record(unit.encoded_mac_ns - unit.start_mac_ns);
        self.queued.record(unit.forwarded_ns - unit.encoded_mac_ns);
        if let Some(interval) = unit.interval_ns {
            self.interval.record(interval);
        }
        match unit.outcome {
            Forwarded::Sent => {
                add(&self.sent, 1);
                add(&self.keyframes, u64::from(unit.keyframe));
                add(&self.bytes, u64::from(unit.bytes));
                self.send.record(unit.done_ns - unit.forwarded_ns);
                self.headroom.record(unit.display_mac_ns - unit.done_ns);
            }
            Forwarded::Stale => add(&self.stale, 1),
            Forwarded::AwaitingKeyframe => add(&self.awaiting_keyframe, 1),
            Forwarded::NoHeadset => add(&self.no_headset, 1),
            Forwarded::Background | Forwarded::NotRunning => {}
        }
    }
}

#[derive(Default)]
pub struct AudioCounters {
    pub packets: AtomicU64,
    /// Packets with no headset ready for them.
    pub dropped: AtomicU64,
    /// Captured frames the capture dropped because the sender fell behind.
    pub overrun_frames: AtomicU64,
}

/// The cumulative counts rates are taken from.
#[derive(Clone, Copy)]
enum Count {
    TxUrgent,
    TxAudio,
    TxVideo,
    Rx,
    Stalls,
    Submitted,
    Sent,
    Keyframes,
    Bytes,
    Stale,
    AwaitingKeyframe,
    NoHeadset,
    LostBefore,
    KeyframeRequests,
    AudioPackets,
    AudioDropped,
    AudioOverrun,
    Tracking,
}

const COUNTS: usize = Count::Tracking as usize + 1;
/// Rates are taken over the last second, so a 10 Hz sample of a 90 Hz count is not ±10 %.
const RATE_SPAN: usize = super::catalog::SCALAR_HZ as usize;

/// The current link's traffic folded into totals that survive a new link.
#[derive(Default)]
struct LinkTotals {
    traffic: Option<Arc<Traffic>>,
    last: [u64; 5],
    totals: [u64; 5],
}

impl LinkTotals {
    fn follow(&mut self, traffic: Option<Arc<Traffic>>) -> bool {
        let same = match (&self.traffic, &traffic) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.last = [0; 5];
            self.traffic = traffic;
        }
        if let Some(t) = &self.traffic {
            let now = [
                t.sent_bytes(Carried::Urgent),
                t.sent_bytes(Carried::Audio),
                t.sent_bytes(Carried::Video),
                t.received_bytes(),
                t.stalls(),
            ];
            for ((total, now), last) in self.totals.iter_mut().zip(now).zip(self.last) {
                *total += now.saturating_sub(last);
            }
            self.last = now;
        }
        !same
    }
}

/// What one look at the headset state copied.
#[derive(Default)]
pub struct Seen {
    tracking: Option<Tracking>,
    live: bool,
    sample_mac_ns: i64,
    received_ns: i64,
    rtt_ns: Option<i64>,
    rtt_best_ns: Option<i64>,
    offset_ns: Option<i64>,
    route: Option<Route>,
    client_stats: Option<(ClientStats, i64)>,
}

impl Seen {
    /// The newest tracking sample's time, Mac clock, while tracking arrives.
    pub fn live_sample_mac_ns(&self) -> Option<i64> {
        (self.live && self.tracking.is_some()).then_some(self.sample_mac_ns)
    }

    /// The headset's latest mean lateness of shown pictures (ms) and when it arrived, Mac clock.
    pub fn lateness_report(&self) -> Option<(f32, i64)> {
        self.client_stats
            .as_ref()
            .map(|(stats, at)| (stats.lateness_ms_mean, *at))
    }

    /// Tracking arriving with its newest sample at `sample_mac_ns`, and a lateness report.
    #[cfg(test)]
    pub fn streaming(sample_mac_ns: i64, (lateness_ms, at): (f32, i64)) -> Seen {
        Seen {
            tracking: Some(Tracking::default()),
            live: true,
            sample_mac_ns,
            received_ns: sample_mac_ns,
            client_stats: Some((
                ClientStats {
                    lateness_ms_mean: lateness_ms,
                    ..ClientStats::default()
                },
                at,
            )),
            ..Seen::default()
        }
    }
}

pub struct Sampler {
    hub: Arc<Hub>,
    headset: Arc<Headset>,
    link: LinkTotals,
    history: VecDeque<(Instant, [u64; COUNTS])>,
    offset_base: Option<i64>,
    client_stats_at: i64,
}

fn nan() -> f32 {
    f32::NAN
}

fn ms(ns: i64) -> f32 {
    (ns as f64 / 1e6) as f32
}

fn opt(value: Option<f64>) -> f32 {
    value.map_or(f32::NAN, |v| v as f32)
}

impl Sampler {
    pub fn new(hub: Arc<Hub>, headset: Arc<Headset>) -> Sampler {
        Sampler {
            hub,
            headset,
            link: LinkTotals::default(),
            history: VecDeque::with_capacity(RATE_SPAN + 1),
            offset_base: None,
            client_stats_at: 0,
        }
    }

    pub fn look(&self) -> Seen {
        let state = self.headset.state();
        Seen {
            tracking: state.tracked.sample.as_ref().map(|(t, _)| t.clone()),
            live: state.tracked.live,
            sample_mac_ns: state.tracked.sample.as_ref().map_or(0, |(_, at)| *at),
            received_ns: state.tracking_received_ns,
            rtt_ns: state.clock.last_round_trip_ns(),
            rtt_best_ns: state.clock.round_trip_ns(),
            offset_ns: state.clock.is_synced().then(|| state.clock.offset_ns()),
            route: state.route,
            client_stats: state.client_stats,
        }
    }

    /// The scalars' row; rates are over the last second of samples.
    pub fn scalars(&mut self, seen: &Seen, now: Instant) -> Vec<f32> {
        let mut row = vec![nan(); scalar::WIDTH];
        let traffic = self.headset.traffic();
        if self.link.follow(traffic.clone()) {
            self.offset_base = None;
        }
        let counters = &self.hub.telemetry;
        let load = |c: &AtomicU64| c.load(Ordering::Relaxed);
        let v = &counters.video;
        let a = &counters.audio;
        let mut counts = [0u64; COUNTS];
        counts[Count::TxUrgent as usize] = self.link.totals[0];
        counts[Count::TxAudio as usize] = self.link.totals[1];
        counts[Count::TxVideo as usize] = self.link.totals[2];
        counts[Count::Rx as usize] = self.link.totals[3];
        counts[Count::Stalls as usize] = self.link.totals[4];
        counts[Count::Submitted as usize] = load(&v.submitted);
        counts[Count::Sent as usize] = load(&v.sent);
        counts[Count::Keyframes as usize] = load(&v.keyframes);
        counts[Count::Bytes as usize] = load(&v.bytes);
        counts[Count::Stale as usize] = load(&v.stale);
        counts[Count::AwaitingKeyframe as usize] = load(&v.awaiting_keyframe);
        counts[Count::NoHeadset as usize] = load(&v.no_headset);
        counts[Count::LostBefore as usize] = load(&v.lost_before);
        counts[Count::KeyframeRequests as usize] = load(&counters.keyframe_requests);
        counts[Count::AudioPackets as usize] = load(&a.packets);
        counts[Count::AudioDropped as usize] = load(&a.dropped);
        counts[Count::AudioOverrun as usize] = load(&a.overrun_frames);
        counts[Count::Tracking as usize] = load(&counters.tracking_samples);
        self.history.push_back((now, counts));
        while self.history.len() > RATE_SPAN + 1 {
            self.history.pop_front();
        }
        let (then, before) = self.history.front().copied().expect("just pushed");
        let seconds = now.duration_since(then).as_secs_f64();
        let rate = |c: Count| {
            if seconds <= 0.0 {
                return nan();
            }
            (counts[c as usize].saturating_sub(before[c as usize]) as f64 / seconds) as f32
        };

        let linked = seen.route.is_some();
        row[scalar::LINK_UP] = f32::from(u8::from(linked));
        row[scalar::LINK_ROUTE] = match seen.route {
            None => 0.0,
            Some(Route::Adb) => 1.0,
            Some(Route::UsbNetwork) => 2.0,
            Some(Route::Wifi) => 3.0,
        };
        if linked {
            row[scalar::RTT] = seen.rtt_ns.map_or(nan(), ms);
            row[scalar::RTT_BEST] = seen.rtt_best_ns.map_or(nan(), ms);
            if let Some(offset) = seen.offset_ns {
                let base = *self.offset_base.get_or_insert(offset);
                row[scalar::OFFSET_DRIFT] = ((offset - base) as f64 / 1e3) as f32;
            }
        }
        row[scalar::TX_URGENT] = rate(Count::TxUrgent);
        row[scalar::TX_AUDIO] = rate(Count::TxAudio);
        row[scalar::TX_VIDEO] = rate(Count::TxVideo);
        row[scalar::TX_MBPS] =
            (row[scalar::TX_URGENT] + row[scalar::TX_AUDIO] + row[scalar::TX_VIDEO]) * 8.0 / 1e6;
        row[scalar::RX] = rate(Count::Rx);
        row[scalar::STALLS] = rate(Count::Stalls);
        if let Some(t) = &traffic {
            row[scalar::QUEUE_MAX] = t.take_queued_max() as f32;
            let (wait, write) = (t.wait.take(), t.write.take());
            row[scalar::WAIT_MAX] = opt(wait.max_ms);
            row[scalar::WRITE_MEAN] = opt(write.mean_ms);
            row[scalar::WRITE_MAX] = opt(write.max_ms);
        }

        row[scalar::SUBMITTED] = rate(Count::Submitted);
        row[scalar::SENT] = rate(Count::Sent);
        row[scalar::KEYFRAMES] = rate(Count::Keyframes);
        row[scalar::BITRATE] = rate(Count::Bytes) * 8.0 / 1e6;
        row[scalar::DROPPED_STALE] = rate(Count::Stale);
        row[scalar::DROPPED_AWAITING_KEYFRAME] = rate(Count::AwaitingKeyframe);
        row[scalar::DROPPED_NO_HEADSET] = rate(Count::NoHeadset);
        row[scalar::DROPPED] = row[scalar::DROPPED_STALE]
            + row[scalar::DROPPED_AWAITING_KEYFRAME]
            + row[scalar::DROPPED_NO_HEADSET];
        row[scalar::LOST_BEFORE] = rate(Count::LostBefore);
        let mean_max = |w: &Window, mean: usize, max: Option<usize>, row: &mut Vec<f32>| {
            let Taken {
                mean_ms, max_ms, ..
            } = w.take();
            row[mean] = opt(mean_ms);
            if let Some(max) = max {
                row[max] = opt(max_ms);
            }
        };
        mean_max(
            &v.start_to_encoded,
            scalar::START_TO_ENCODED,
            Some(scalar::START_TO_ENCODED_MAX),
            &mut row,
        );
        mean_max(
            &v.interval,
            scalar::FRAME_INTERVAL,
            Some(scalar::FRAME_INTERVAL_MAX),
            &mut row,
        );
        mean_max(&v.queued, scalar::QUEUED, None, &mut row);
        mean_max(&v.send, scalar::SEND, Some(scalar::SEND_MAX), &mut row);
        mean_max(&v.headroom, scalar::HEADROOM, None, &mut row);
        row[scalar::KEYFRAME_REQUESTS] = rate(Count::KeyframeRequests);
        let (sessions, running) = self.hub.session_counts();
        row[scalar::SESSIONS] = sessions as f32;
        row[scalar::SESSIONS_RUNNING] = running as f32;
        row[scalar::FOREGROUND] = self.hub.foreground().unwrap_or(0) as f32;

        row[scalar::AUDIO_PACKETS] = rate(Count::AudioPackets);
        row[scalar::AUDIO_DROPPED] = rate(Count::AudioDropped);
        row[scalar::AUDIO_OVERRUN] = rate(Count::AudioOverrun);

        row[scalar::TRACKING_RATE] = rate(Count::Tracking);
        row[scalar::TRACKING_LIVE] = f32::from(u8::from(seen.live));
        if seen.tracking.is_some() && seen.received_ns != 0 {
            row[scalar::TRACKING_AGE] = ms(now_ns() - seen.received_ns);
            row[scalar::TRACKING_LEAD] = ms(seen.sample_mac_ns - seen.received_ns);
        }
        row
    }

    /// The poses' row, `None` while no tracking arrives.
    pub fn poses(&self, seen: &Seen) -> Option<Vec<f32>> {
        let tracking = seen.tracking.as_ref().filter(|_| seen.live)?;
        let mut row = Vec::with_capacity(Track::Poses.width());
        let [left, right] = &tracking.controllers;
        let hand_pose =
            |c: &ControllerState, aim: bool| c.active.then_some(if aim { c.aim } else { c.grip });
        let bodies = [
            Some(tracking.head),
            hand_pose(left, false),
            hand_pose(left, true),
            hand_pose(right, false),
            hand_pose(right, true),
        ];
        debug_assert_eq!(bodies.len(), BODIES.len());
        for body in bodies {
            match body {
                Some(pose) => row.extend(pose_values(&pose)),
                None => row.extend([nan(); POSE_FIELDS.len()]),
            }
        }
        debug_assert_eq!(tracking.controllers.len(), HANDS.len());
        for c in &tracking.controllers {
            let inputs = [
                f32::from(u8::from(c.active)),
                c.trigger,
                c.squeeze,
                c.thumbstick[0],
                c.thumbstick[1],
                c.buttons as f32,
                c.touches as f32,
            ];
            debug_assert_eq!(inputs.len(), INPUT_FIELDS.len());
            row.extend(inputs);
        }
        Some(row)
    }

    /// The headset's report, once per report: its row and when it arrived, Unix ms.
    pub fn client_stats(&mut self, seen: &Seen, unix_ms: u64) -> Option<(Vec<f32>, u64)> {
        let (stats, received) = seen.client_stats?;
        if received == self.client_stats_at {
            return None;
        }
        self.client_stats_at = received;
        let age_ms = ((now_ns() - received).max(0) / 1_000_000) as u64;
        Some((client_values(&stats), unix_ms.saturating_sub(age_ms)))
    }
}

/// Position, orientation and its yaw, pitch and roll in degrees: yaw about +Y (up), pitch about
/// +X, roll about -Z (forward), as OpenXR's axes are.
fn pose_values(pose: &Pose) -> [f32; POSE_FIELDS.len()] {
    let [x, y, z] = pose.position;
    let [qx, qy, qz, qw] = pose.orientation;
    let (yaw, pitch, roll) = Quat::from_array(pose.orientation)
        .normalize()
        .to_euler(EulerRot::YXZ);
    [
        x,
        y,
        z,
        qx,
        qy,
        qz,
        qw,
        yaw.to_degrees(),
        pitch.to_degrees(),
        roll.to_degrees(),
    ]
}

pub fn client_values(s: &ClientStats) -> Vec<f32> {
    let seconds = s.interval_ns as f64 / 1e9;
    let per_second = |n: u32| {
        if seconds > 0.0 {
            (f64::from(n) / seconds) as f32
        } else {
            nan()
        }
    };
    let known = |b: u8| {
        if b == ClientStats::UNKNOWN {
            nan()
        } else {
            f32::from(b)
        }
    };
    let row = vec![
        per_second(s.frames_received),
        per_second(s.frames_decoded),
        per_second(s.frames_displayed),
        per_second(s.frames_skipped),
        per_second(s.frames_decoded.saturating_sub(s.frames_displayed)),
        per_second(s.frames_late),
        s.decode_ms_mean,
        s.decode_ms_max,
        s.lateness_ms_mean,
        s.lateness_ms_max,
        s.decode_queue_max as f32,
        if seconds > 0.0 {
            (s.bytes_received as f64 * 8.0 / 1e6 / seconds) as f32
        } else {
            nan()
        },
        per_second(s.render_frames),
        s.display_period_ms,
        s.frame_interval_ms_mean,
        s.frame_interval_ms_max,
        per_second(s.frames_missed),
        per_second(s.audio_packets),
        per_second(s.audio_late),
        per_second(s.audio_lost),
        per_second(s.audio_dropouts),
        per_second(s.audio_underruns),
        s.audio_buffered_ms,
        known(s.battery_percent),
        known(s.charging),
        known(s.thermal_status),
        f32::from(s.route),
    ];
    debug_assert_eq!(row.len(), Track::Headset.width());
    row
}

#[cfg(test)]
mod tests {
    use openloop_protocol::{ClientTime, Velocity};
    use openloop_stream::Change;
    use openloop_stream::Observer;

    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn yaw_pitch_and_roll_follow_openxr_axes() {
        let turned = Pose {
            position: [1.0, 1.6, -2.0],
            orientation: Quat::from_rotation_y(30f32.to_radians()).to_array(),
        };
        let v = pose_values(&turned);
        assert_eq!(&v[..3], &[1.0, 1.6, -2.0]);
        assert!(
            close(v[7], 30.0) && close(v[8], 0.0) && close(v[9], 0.0),
            "{v:?}"
        );
        let nodding = Pose {
            orientation: (Quat::from_rotation_y(0.5) * Quat::from_rotation_x(-20f32.to_radians()))
                .to_array(),
            ..Pose::IDENTITY
        };
        let v = pose_values(&nodding);
        assert!(
            close(v[7], 0.5f32.to_degrees()) && close(v[8], -20.0),
            "{v:?}"
        );
        let rolled = Pose {
            orientation: Quat::from_rotation_z(10f32.to_radians()).to_array(),
            ..Pose::IDENTITY
        };
        assert!(close(pose_values(&rolled)[9], 10.0));
    }

    #[test]
    fn a_report_becomes_rates_and_unknowns_are_no_value() {
        let stats = ClientStats {
            at: ClientTime(5),
            interval_ns: 500_000_000,
            frames_received: 45,
            frames_decoded: 44,
            frames_displayed: 40,
            bytes_received: 1_000_000,
            battery_percent: 50,
            charging: ClientStats::UNKNOWN,
            thermal_status: 0,
            route: 1,
            ..ClientStats::default()
        };
        let row = client_values(&stats);
        let at = |id: &str| row[Track::Headset.column(id).unwrap()];
        assert_eq!(at("headset.received_fps"), 90.0);
        assert_eq!(at("headset.superseded_fps"), 8.0);
        assert_eq!(at("headset.rx_mbps"), 16.0);
        assert_eq!(at("headset.battery_percent"), 50.0);
        assert!(at("headset.charging").is_nan());
        assert_eq!(at("headset.route"), 1.0);
        let none = client_values(&ClientStats::default());
        assert!(none[0].is_nan(), "no interval, no rate");
    }

    #[test]
    fn rates_come_from_the_counters_over_the_last_second() {
        let hub = Arc::new(Hub::default());
        let headset = Headset::detached();
        let mut sampler = Sampler::new(hub.clone(), headset);
        let start = Instant::now();
        let seen = Seen::default();
        let first = sampler.scalars(&seen, start);
        assert!(first[scalar::SENT].is_nan(), "a rate needs two samples");
        assert_eq!(first[scalar::LINK_UP], 0.0);
        for i in 1..=20u32 {
            for _ in 0..9 {
                hub.telemetry.video.unit(&Unit {
                    outcome: Forwarded::Sent,
                    keyframe: i == 1,
                    bytes: 1000,
                    display_mac_ns: 50_000_000,
                    encoded_mac_ns: 10_000_000,
                    start_mac_ns: 0,
                    forwarded_ns: 12_000_000,
                    done_ns: 13_000_000,
                    gap: 0,
                    interval_ns: Some(11_000_000),
                });
            }
            hub.changed(&Default::default(), Change::Tracking);
            let row = sampler.scalars(&seen, start + std::time::Duration::from_millis(100) * i);
            if i == 20 {
                assert!(close(row[scalar::SENT], 90.0), "{}", row[scalar::SENT]);
                assert!(close(row[scalar::BITRATE], 0.72));
                assert!(close(row[scalar::TRACKING_RATE], 10.0));
                assert!(close(row[scalar::START_TO_ENCODED], 10.0));
                assert!(close(row[scalar::QUEUED], 2.0));
                assert!(close(row[scalar::SEND], 1.0));
                assert!(close(row[scalar::HEADROOM], 37.0));
                assert_eq!(row[scalar::DROPPED], 0.0);
                assert_eq!(row[scalar::SESSIONS], 0.0);
            }
        }
        hub.telemetry.video.unit(&Unit {
            outcome: Forwarded::Background,
            keyframe: false,
            bytes: 1,
            display_mac_ns: 0,
            encoded_mac_ns: 0,
            start_mac_ns: 0,
            forwarded_ns: 0,
            done_ns: 0,
            gap: 3,
            interval_ns: None,
        });
        assert_eq!(
            hub.telemetry.video.submitted.load(Ordering::Relaxed),
            180,
            "a session behind is not counted"
        );
    }

    #[test]
    fn poses_follow_live_tracking_and_inactive_hands_have_none() {
        let hub = Arc::new(Hub::default());
        let sampler = Sampler::new(hub, Headset::detached());
        assert!(sampler.poses(&Seen::default()).is_none());
        let mut tracking = Tracking {
            head: Pose::IDENTITY,
            head_velocity: Velocity::default(),
            ..Default::default()
        };
        tracking.controllers[1] = ControllerState {
            active: true,
            grip: Pose {
                position: [0.3, 1.0, -0.4],
                ..Pose::IDENTITY
            },
            aim: Pose::IDENTITY,
            trigger: 0.5,
            buttons: 0b101,
            ..Default::default()
        };
        let seen = Seen {
            tracking: Some(tracking),
            live: true,
            ..Seen::default()
        };
        let row = sampler.poses(&seen).unwrap();
        assert_eq!(row.len(), Track::Poses.width());
        let at = |id: &str| row[Track::Poses.column(id).unwrap()];
        assert_eq!(at("head.qw"), 1.0);
        assert!(at("left.grip.x").is_nan());
        assert_eq!(at("left.active"), 0.0);
        assert_eq!(at("right.grip.z"), -0.4);
        assert_eq!(at("right.trigger"), 0.5);
        assert_eq!(at("right.buttons"), 5.0);
    }
}
