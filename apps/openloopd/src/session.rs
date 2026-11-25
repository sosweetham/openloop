//! One app session: the shared-memory region `openloopd` made for it, the records published there,
//! and the thread that forwards the app's encoded video and haptics to the headset
//! (docs/ARCHITECTURE.md § Runtime ↔ openloopd). Its sound goes through `audio`.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use openloop_ipc::records::{ClockMapping, FrameTiming, Message, SessionState};
use openloop_ipc::{AccessUnits, PopError, Publisher, SessionRegion, now_ns};
use openloop_protocol::Haptics;
use openloop_stream::{Change, DisplayLatency, HeadsetState, PIPELINE_LATENCY_NS, shared};

use crate::audio::Tally;
use crate::log;
use crate::report::SessionReport;
use crate::stage::{Forwarded, Stage};
use crate::telemetry::Unit;

/// How often an idle forwarder looks at its session without being rung.
const IDLE_WAKE_NS: i64 = 100_000_000;
/// How often a stream waiting for a keyframe asks the app again.
const KEYFRAME_RETRY_NS: i64 = 250_000_000;

/// Who a session belongs to: a process, told apart from a later one with the same PID by its
/// audit token's PID version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Owner {
    pub pid: i32,
    pub pid_version: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Created,
    Running,
    Ended,
    Destroyed,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Created => "created",
            Phase::Running => "running",
            Phase::Ended => "ended",
            Phase::Destroyed => "destroyed",
        }
    }

    fn from_u8(value: u8) -> Phase {
        match value {
            0 => Phase::Created,
            1 => Phase::Running,
            2 => Phase::Ended,
            _ => Phase::Destroyed,
        }
    }
}

pub struct Session {
    pub id: u64,
    pub owner: Owner,
    pub app: String,
    pub engine: String,
    /// The app's PID from its connection's audit token, which is what its sound is captured
    /// by; `None` without a token.
    pub audio_pid: Option<i32>,
    pub audio: Tally,
    region: SessionRegion,
    records: Mutex<Records>,
    phase: AtomicU8,
    /// The latency in the timing record now, for the threads that time this session's frames.
    display_latency_ns: AtomicI64,
}

/// The single writer's side of every record `openloopd` publishes in the region.
struct Records {
    headset: Publisher,
    tracking: Publisher,
    clock: Publisher,
    timing_publisher: Publisher,
    state: Publisher,
    current: SessionState,
    published: Option<SessionState>,
    last_headset: Option<openloop_ipc::records::HeadsetInfo>,
    /// The timing record last published, `None` before a headset.
    timing: Option<FrameTiming>,
    latency: DisplayLatency,
}

impl Session {
    pub fn new(
        id: u64,
        owner: Owner,
        app: String,
        engine: String,
        audio_pid: Option<i32>,
        boot_id: u64,
    ) -> io::Result<Arc<Session>> {
        let region = SessionRegion::create(id, boot_id, now_ns())?;
        let records = Records {
            headset: region.headset.publisher(),
            tracking: region.tracking.publisher(),
            clock: region.clock.publisher(),
            timing_publisher: region.timing.publisher(),
            state: region.state.publisher(),
            current: SessionState::default(),
            published: None,
            last_headset: None,
            timing: None,
            latency: DisplayLatency::default(),
        };
        region.beat(now_ns());
        Ok(Arc::new(Session {
            id,
            owner,
            app,
            engine,
            audio_pid,
            audio: Tally::default(),
            region,
            records: Mutex::new(records),
            phase: AtomicU8::new(Phase::Created as u8),
            display_latency_ns: AtomicI64::new(PIPELINE_LATENCY_NS),
        }))
    }

    pub fn region(&self) -> &SessionRegion {
        &self.region
    }

    /// How long after its deadline a frame of this session is predicted to be seen, as its
    /// timing record says.
    pub fn display_latency_ns(&self) -> i64 {
        self.display_latency_ns.load(Ordering::Relaxed)
    }

    pub fn phase(&self) -> Phase {
        Phase::from_u8(self.phase.load(Ordering::Acquire))
    }

    /// Wakes the forwarder so it acts on the new phase at once.
    pub fn set_phase(&self, phase: Phase) {
        self.phase.store(phase as u8, Ordering::Release);
        self.region.openloopd_bell.ring();
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Publishes everything the headset state holds, for a session that has just been made.
    pub fn reflect_all(&self, state: &HeadsetState) {
        let now = now_ns();
        let mut records = self.records();
        let r = &mut *records;
        self.publish_headset(r, state);
        self.publish_tracking(r, state, now);
        self.publish_clock(r, state, now);
        r.current.recenters = state.recenters;
        r.current.flags = flags(state);
        self.publish_state(r);
    }

    /// Publishes what one change on the link thread touched. `foreground`: the session's
    /// video is the one the headset shows, so the headset's keyframe requests are its.
    pub fn reflect(&self, state: &HeadsetState, change: Change, foreground: bool) {
        let now = now_ns();
        let mut records = self.records();
        let r = &mut *records;
        match change {
            Change::Tracking => self.publish_tracking(r, state, now),
            Change::Clock => self.publish_clock(r, state, now),
            Change::Linked | Change::Unlinked | Change::Profile => {
                if matches!(change, Change::Linked) {
                    // Another link may take another route, with a latency of its own.
                    r.latency = DisplayLatency::default();
                    self.publish_timing(r);
                }
                self.publish_headset(r, state);
                self.publish_tracking(r, state, now);
            }
            Change::Recenter => {
                r.current.recenters = state.recenters;
                r.current.last_recenter_mac_ns = now;
            }
            Change::KeyframeRequest if foreground => r.current.keyframe_requests += 1,
            // Only the session in front has its frames shown, so only its lateness is reported.
            Change::ClientStats if foreground => {
                if let Some((stats, _)) = &state.client_stats
                    && r.latency
                        .observe(stats.frames_displayed, stats.lateness_ms_mean)
                {
                    self.publish_timing(r);
                }
            }
            Change::KeyframeRequest
            | Change::ClientStats
            | Change::Focus
            | Change::Refused { .. }
            | Change::Launch { .. }
            | Change::Stop { .. } => {}
        }
        r.current.flags = flags(state);
        self.publish_state(r);
    }

    /// Asks the app's encoder for a keyframe.
    pub fn request_keyframe(&self) {
        let mut records = self.records();
        records.current.keyframe_requests += 1;
        self.publish_state(&mut records);
    }

    fn publish_headset(&self, r: &mut Records, state: &HeadsetState) {
        let Some(profile) = &state.profile else {
            return;
        };
        let info = shared::headset_info(profile, state.greeted());
        if r.last_headset != Some(info) {
            self.region.headset.publish(&mut r.headset, &info);
            r.last_headset = Some(info);
            r.current.headset_generation += 1;
            // No schedule until frames are paced to the headset (R2 S4): only its period and
            // the latency `xrWaitFrame` predicts display by.
            r.timing = Some(FrameTiming {
                period_ns: (1e9 / f64::from(profile.refresh_rate.max(1.0))) as i64,
                ..FrameTiming::default()
            });
            self.publish_timing(r);
        }
    }

    /// Republishes the timing record with the latency learnt so far; nothing before a headset.
    fn publish_timing(&self, r: &mut Records) {
        let Some(timing) = r.timing.as_mut() else {
            return;
        };
        timing.latency_ns = r.latency.latency_ns();
        let timing = *timing;
        self.region.timing.publish(&mut r.timing_publisher, &timing);
        self.display_latency_ns
            .store(timing.latency_ns, Ordering::Relaxed);
    }

    fn publish_tracking(&self, r: &mut Records, state: &HeadsetState, now: i64) {
        if let Some(sample) = shared::tracking_sample(&state.tracked, now) {
            self.region.tracking.publish(&mut r.tracking, &sample);
        }
    }

    fn publish_clock(&self, r: &mut Records, state: &HeadsetState, now: i64) {
        let Some(round_trip_ns) = state.clock.round_trip_ns() else {
            return;
        };
        let mapping = ClockMapping {
            offset_ns: state.clock.offset_ns(),
            round_trip_ns,
            measured_mac_ns: now,
            flags: ClockMapping::SYNCED,
        };
        self.region.clock.publish(&mut r.clock, &mapping);
    }

    fn publish_state(&self, r: &mut Records) {
        if r.published != Some(r.current) {
            self.region.state.publish(&mut r.state, &r.current);
            r.published = Some(r.current);
        }
    }
}

fn flags(state: &HeadsetState) -> u64 {
    let mut flags = 0;
    if state.ready_for_video() {
        flags |= SessionState::LINK_UP;
    }
    if state.app_focused() {
        flags |= SessionState::FOCUSED;
    }
    flags
}

/// What the forwarder keeps between access units.
pub struct Video {
    /// The headset cannot decode what comes next without a keyframe: the stream is new, or a
    /// frame of it was lost.
    pub needs_keyframe: bool,
    last_request_ns: i64,
}

/// Forwards the session's access units and haptics until it is destroyed, then ends its stream
/// and writes its report.
pub fn spawn_forwarder(session: Arc<Session>, stage: Arc<Stage>, reports: PathBuf) {
    let name = format!("openloopd-session-{}", session.id);
    let spawned = thread::Builder::new()
        .name(name)
        .spawn(move || forward(&session, &stage, reports));
    if let Err(e) = spawned {
        log!("cannot start a forwarder: {e}");
    }
}

fn forward(session: &Session, stage: &Stage, reports: PathBuf) {
    let region = session.region();
    let mut events = region.to_openloopd.consumer();
    let mut units = region.access_units.consumer();
    let mut buffer = vec![0u8; AccessUnits::MAX_BYTES];
    let mut video = Video {
        needs_keyframe: true,
        last_request_ns: i64::MIN,
    };
    let mut report = SessionReport::new(session);
    let mut corrupt = false;
    let mut last_encoded: Option<i64> = None;
    loop {
        let seen = region.openloopd_bell.rings();
        let phase = session.phase();
        while !corrupt {
            match region.to_openloopd.pop(&mut events) {
                Ok(Some(event)) => match event.decode() {
                    Ok(message) => haptic(session, stage, message, &mut report),
                    Err(bad) => {
                        log!(
                            "session {}: ignoring a malformed event {:?}",
                            session.id,
                            bad.0
                        );
                    }
                },
                Ok(None) => break,
                Err(_) => {
                    log!(
                        "session {}: its event ring is corrupt; ignoring it",
                        session.id
                    );
                    corrupt = true;
                }
            }
        }
        while !corrupt {
            match region.access_units.pop_into(&mut units, &mut buffer) {
                Ok(Some(unit)) => {
                    let data = &buffer[..unit.len as usize];
                    let forwarded_ns = now_ns();
                    let outcome = if phase == Phase::Running {
                        stage.forward(session, &unit, data, &mut video)
                    } else {
                        Forwarded::NotRunning
                    };
                    let done_ns = now_ns();
                    if matches!(outcome, Forwarded::AwaitingKeyframe | Forwarded::Stale) {
                        ask_for_keyframe(session, &mut video, &mut report);
                    }
                    let latency_ns = session.display_latency_ns();
                    let gap = report.access_unit(&unit, outcome, latency_ns);
                    stage.counters().video.unit(&Unit {
                        outcome,
                        keyframe: unit.keyframe(),
                        bytes: unit.len,
                        display_mac_ns: unit.display_mac_ns,
                        encoded_mac_ns: unit.encoded_mac_ns,
                        start_mac_ns: unit.display_mac_ns.saturating_sub(latency_ns),
                        forwarded_ns,
                        done_ns,
                        gap,
                        interval_ns: last_encoded.map(|last| unit.encoded_mac_ns - last),
                    });
                    last_encoded = Some(unit.encoded_mac_ns);
                }
                Ok(None) => break,
                Err(PopError::Corrupt | PopError::BufferTooSmall { .. }) => {
                    log!(
                        "session {}: its video ring is corrupt; ignoring it",
                        session.id
                    );
                    corrupt = true;
                }
            }
        }
        if phase != Phase::Running {
            stage.end_stream_of(session.id);
            video.needs_keyframe = true;
        }
        if phase == Phase::Destroyed {
            break;
        }
        // Errors here are the kernel refusing the wait; the loop just looks again.
        let _ = region
            .openloopd_bell
            .wait(seen, Some(now_ns().saturating_add(IDLE_WAKE_NS)));
    }
    report.finish(corrupt, &session.audio);
    match report.write(&reports) {
        Ok(path) => log!("session {} report: {}", session.id, path.display()),
        Err(e) => log!("session {}: cannot write its report: {e}", session.id),
    }
}

fn ask_for_keyframe(session: &Session, video: &mut Video, report: &mut SessionReport) {
    let now = now_ns();
    if now.saturating_sub(video.last_request_ns) >= KEYFRAME_RETRY_NS {
        session.request_keyframe();
        video.last_request_ns = now;
        report.keyframe_requested();
    }
}

fn haptic(session: &Session, stage: &Stage, message: Message, report: &mut SessionReport) {
    let haptics = match message {
        Message::Haptic {
            hand,
            amplitude,
            duration_ns,
            frequency_hz,
        } => Haptics {
            hand: hand as u8,
            amplitude,
            duration_ns,
            frequency: frequency_hz,
        },
        Message::StopHaptic { hand } => Haptics {
            hand: hand as u8,
            amplitude: 0.0,
            duration_ns: 0,
            frequency: 0.0,
        },
        _ => return,
    };
    if stage.haptic(session, &haptics) {
        report.haptic();
    }
}

#[cfg(test)]
mod tests {
    use openloop_protocol::{ClientStats, DeviceProfile};

    use super::*;

    fn latency_published(session: &Session) -> i64 {
        session.region().timing.latest().unwrap().value.latency_ns
    }

    #[test]
    fn the_session_in_front_learns_its_display_latency_from_the_headset() {
        let owner = Owner {
            pid: 4243,
            pid_version: 1,
        };
        let session = Session::new(8, owner, "test".into(), String::new(), None, 1).unwrap();
        let mut state = HeadsetState::default();
        state.profile = Some(DeviceProfile {
            refresh_rate: 90.0,
            ..DeviceProfile::default()
        });
        session.reflect(&state, Change::Profile, true);
        assert_eq!(latency_published(&session), PIPELINE_LATENCY_NS);

        let late = ClientStats {
            frames_displayed: 90,
            lateness_ms_mean: 24.0,
            ..ClientStats::default()
        };
        state.client_stats = Some((late, 0));
        session.reflect(&state, Change::ClientStats, false);
        assert_eq!(
            latency_published(&session),
            PIPELINE_LATENCY_NS,
            "a session behind"
        );

        session.reflect(&state, Change::ClientStats, true);
        assert_eq!(latency_published(&session), 52_000_000);
        assert_eq!(session.display_latency_ns(), 52_000_000);

        session.reflect(&state, Change::Linked, true);
        assert_eq!(
            latency_published(&session),
            PIPELINE_LATENCY_NS,
            "a new link"
        );
        assert_eq!(session.display_latency_ns(), PIPELINE_LATENCY_NS);
    }
}
