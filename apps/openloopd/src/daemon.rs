//! The NSXPC service apps' runtimes call, and the publishing of the headset's state into every
//! session's region (docs/ARCHITECTURE.md § Runtime ↔ openloopd).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

#[cfg(target_os = "macos")]
use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};
use openloop_ipc::control::{Hello, Peer, Service, SessionGrant, Status, Welcome};
use openloop_ipc::now_ns;
use openloop_ipc::records::HeadsetInfo;
use openloop_protocol::Message;
use openloop_stream::{Change, HeadsetState, Observer, Reply, Route, shared};

use crate::audio::Audio;
use crate::library;
use crate::log;
use crate::media;
use crate::session::{Owner, Phase, Session, spawn_forwarder};
use crate::stage::Stage;
use crate::telemetry::Counters;
use crate::wifi::Wifi;

/// The beat a runtime watches to tell a live `openloopd` from a gone one.
const HEARTBEAT: Duration = Duration::from_millis(100);
const SESSIONS_PER_APP: usize = 4;
const SESSIONS: usize = 16;
/// The headset links over adb at once and over USB networking only once its user has approved
/// it; an adb link that lasts this long without USB networking has a reason worth telling.
const USB_NETWORK_HINT_AFTER_NS: i64 = 30_000_000_000;

/// Every session's region, kept current from the link thread, and which session is in front.
#[derive(Default)]
pub struct Hub {
    sessions: Mutex<Vec<Arc<Session>>>,
    /// The session begun last, 0 for none: its video is what the headset shows.
    foreground: AtomicU64,
    /// Whether the headset's USB network is up; unset while USB networking is off.
    usb_network: OnceLock<Arc<AtomicBool>>,
    /// When the current link came up over adb, 0 if it did not.
    adb_since: AtomicI64,
    hinted: AtomicBool,
    /// Unix time in milliseconds when the current link came up.
    linked_ms: AtomicU64,
    /// The app library's thread, told of what concerns it.
    library: OnceLock<Sender<library::Event>>,
    /// The media service, told the headset's media requests and of every link change.
    media: OnceLock<Sender<media::Event>>,
    /// The media playback that holds the headset's sound, 0 for none (docs/ARCHITECTURE.md
    /// § Media).
    media_playing: Arc<AtomicU32>,
    /// Wi-Fi, told the headset's requests to pair; unset while Wi-Fi is off.
    wifi: OnceLock<Arc<Wifi>>,
    /// What the link thread and the forwarders count for telemetry.
    pub telemetry: Counters,
}

/// One session, as the control API shows it.
pub struct SessionView {
    pub id: u64,
    pub app: String,
    pub engine: String,
    pub pid: i32,
    pub foreground: bool,
    pub phase: Phase,
}

impl Hub {
    fn sessions(&self) -> MutexGuard<'_, Vec<Arc<Session>>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn foreground(&self) -> Option<u64> {
        Some(self.foreground.load(Ordering::Acquire)).filter(|&id| id != 0)
    }

    pub(crate) fn bring_forward(&self, session: u64) {
        self.foreground.store(session, Ordering::Release);
        self.tell_library(library::Event::Changed);
    }

    /// Clears the foreground if it is still `session`.
    fn step_back(&self, session: u64) {
        if self
            .foreground
            .compare_exchange(session, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.tell_library(library::Event::Changed);
        }
    }

    /// The pids of the session in front: its connection's and its audit token's.
    pub fn foreground_pids(&self) -> Vec<i32> {
        let Some(id) = self.foreground() else {
            return Vec::new();
        };
        let sessions = self.sessions();
        let Some(session) = sessions.iter().find(|s| s.id == id) else {
            return Vec::new();
        };
        let mut pids = vec![session.owner.pid];
        pids.extend(session.audio_pid.filter(|&pid| pid != session.owner.pid));
        pids
    }

    /// How long after its deadline a frame of the running session in front is predicted to be
    /// seen; `None` when no session runs in front.
    pub fn foreground_display_latency_ns(&self) -> Option<i64> {
        let id = self.foreground()?;
        self.sessions()
            .iter()
            .find(|s| s.id == id && s.phase() == Phase::Running)
            .map(|s| s.display_latency_ns())
    }

    pub fn watch_library(&self, events: Sender<library::Event>) {
        let _ = self.library.set(events);
    }

    fn tell_library(&self, event: library::Event) {
        if let Some(events) = self.library.get() {
            let _ = events.send(event);
        }
    }

    pub fn watch_media(&self, events: Sender<media::Event>) {
        let _ = self.media.set(events);
    }

    pub fn watch_wifi(&self, wifi: Arc<Wifi>) {
        let _ = self.wifi.set(wifi);
    }

    fn tell_media(&self, event: media::Event) {
        if let Some(events) = self.media.get() {
            let _ = events.send(event);
        }
    }

    /// What the media service sets while a playback holds the headset's sound.
    pub fn media_playing(&self) -> Arc<AtomicU32> {
        self.media_playing.clone()
    }

    /// Media plays in the headset, so the apps' sound waits.
    pub fn media_has_sound(&self) -> bool {
        self.media_playing.load(Ordering::Acquire) != 0
    }

    pub fn linked_ms(&self) -> u64 {
        self.linked_ms.load(Ordering::Acquire)
    }

    /// The sessions now. The list's lock is held only to copy their handles, and never with the
    /// headset state's, which the link thread takes before it.
    pub fn session_views(&self) -> Vec<SessionView> {
        let sessions = self.sessions().clone();
        let foreground = self.foreground();
        sessions
            .iter()
            .map(|s| SessionView {
                id: s.id,
                app: s.app.clone(),
                engine: s.engine.clone(),
                pid: s.owner.pid,
                foreground: Some(s.id) == foreground,
                phase: s.phase(),
            })
            .collect()
    }

    /// How many sessions there are and how many of them run, without copying them.
    pub fn session_counts(&self) -> (usize, usize) {
        let sessions = self.sessions();
        let running = sessions
            .iter()
            .filter(|s| s.phase() == Phase::Running)
            .count();
        (sessions.len(), running)
    }

    pub fn watch_usb_network(&self, present: Arc<AtomicBool>) {
        let _ = self.usb_network.set(present);
    }

    /// Says once per run why a headset stays on adb, if it has for a while.
    fn hint_usb_network(&self, now: i64) {
        let Some(present) = self.usb_network.get() else {
            return;
        };
        let since = self.adb_since.load(Ordering::Acquire);
        if since == 0
            || now - since < USB_NETWORK_HINT_AFTER_NS
            || present.load(Ordering::Acquire)
            || self.hinted.swap(true, Ordering::AcqRel)
        {
            return;
        }
        log!(
            "headset linked over adb; USB networking is not up. Approve it in the headset, {}",
            if cfg!(target_os = "macos") {
                "Allow the accessory on the Mac while it is unlocked, and replug if the Mac was \
                 locked when the cable went in."
            } else {
                "and replug the cable if it stays down."
            }
        );
    }

    /// Beats every session's heartbeat, forever, on its own thread.
    pub fn start_heartbeat(self: &Arc<Self>) {
        let hub = self.clone();
        let spawned = thread::Builder::new()
            .name("openloopd-heartbeat".into())
            .spawn(move || {
                loop {
                    let now = now_ns();
                    for session in hub.sessions().iter() {
                        session.region().beat(now);
                    }
                    hub.hint_usb_network(now);
                    thread::sleep(HEARTBEAT);
                }
            });
        if let Err(e) = spawned {
            log!("cannot start the heartbeat: {e}");
        }
    }
}

impl Observer for Hub {
    fn media(&self, request: Message, link: u64) {
        self.tell_media(media::Event::Request {
            request: Box::new(request),
            link,
        });
    }

    fn pair_wifi(&self, key: [u8; 32], route: Route, reply: Reply) {
        if let Some(wifi) = self.wifi.get() {
            wifi.asked(key, route, reply);
        }
    }

    fn changed(&self, state: &HeadsetState, change: Change) {
        match change {
            Change::Linked => {
                self.tell_library(library::Event::Link);
                self.tell_media(media::Event::Link { link: state.link() });
                self.linked_ms
                    .store(crate::log::unix_ms(), Ordering::Release);
                let adb = state.route == Some(Route::Adb);
                self.adb_since
                    .store(if adb { now_ns() } else { 0 }, Ordering::Release);
                match state.route {
                    Some(route) => log!("headset connected over {route}"),
                    None => log!("headset connected"),
                }
            }
            Change::Unlinked => {
                self.tell_library(library::Event::Link);
                self.tell_media(media::Event::Link { link: state.link() });
                self.adb_since.store(0, Ordering::Release);
                log!("headset disconnected");
            }
            Change::Profile => {
                self.tell_library(library::Event::Greeted);
                if let Some(p) = &state.profile {
                    log!(
                        "headset is {:?}: {}x{} per eye at {} Hz, {}, HDR {:#x}, decoders {:?}",
                        p.name,
                        p.eye_width,
                        p.eye_height,
                        p.refresh_rate,
                        if p.supports_hevc { "HEVC" } else { "H.264" },
                        p.hdr,
                        p.video_decoders
                    );
                }
            }
            Change::Refused { version } => log!(
                "refused a headset speaking protocol {version}, not {}: install this checkout's \
                 Quest app (scripts/quest-apk.sh --install)",
                openloop_protocol::PROTOCOL_VERSION
            ),
            Change::Recenter => log!("headset recentred"),
            Change::Focus => log!(
                "apps {} input focus",
                if state.app_focused() { "have" } else { "lose" }
            ),
            Change::Tracking => {
                self.telemetry
                    .tracking_samples
                    .fetch_add(1, Ordering::Relaxed);
            }
            Change::KeyframeRequest => {
                self.telemetry
                    .keyframe_requests
                    .fetch_add(1, Ordering::Relaxed);
            }
            Change::Clock | Change::ClientStats => {}
            Change::Launch { id } => self.tell_library(library::Event::Launch(id)),
            Change::Stop { id } => self.tell_library(library::Event::Stop(id)),
        }
        let foreground = self.foreground();
        for session in self.sessions().iter() {
            session.reflect(state, change, Some(session.id) == foreground);
        }
    }
}

/// What an app said about itself in `hello`.
struct Client {
    app: String,
    engine: String,
}

pub struct Daemon {
    hub: Arc<Hub>,
    stage: Arc<Stage>,
    audio: Audio,
    clients: Mutex<HashMap<Owner, Client>>,
    boot_id: u64,
    registry_id: u64,
    next_session: AtomicU64,
    reports: PathBuf,
}

impl Daemon {
    pub fn new(hub: Arc<Hub>, stage: Arc<Stage>, audio: Audio, reports: PathBuf) -> Daemon {
        let registry_id = gpu_registry_id();
        Daemon {
            hub,
            stage,
            audio,
            clients: Mutex::default(),
            boot_id: now_ns() as u64 ^ (u64::from(std::process::id()) << 40),
            registry_id,
            next_session: AtomicU64::new(1),
            reports,
        }
    }

    fn clients(&self) -> MutexGuard<'_, HashMap<Owner, Client>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The last headset's profile, kept after its link drops so apps size for it.
    fn headset_info(&self) -> Option<HeadsetInfo> {
        let state = self.stage.headset.state();
        let profile = state.profile.as_ref()?;
        Some(shared::headset_info(profile, state.greeted()))
    }

    fn find(&self, peer: &Peer, session: u64) -> Option<Arc<Session>> {
        let owner = owner(peer);
        self.hub
            .sessions()
            .iter()
            .find(|s| s.id == session && s.owner == owner)
            .cloned()
    }

    fn remove(&self, session: &Arc<Session>) {
        self.hub.sessions().retain(|s| !Arc::ptr_eq(s, session));
        self.leave(session, Phase::Destroyed);
    }

    /// Puts the running session of process `pid`, or of a process in its group, in front as
    /// `xrBeginSession` does, the newest if there are several; false if there is none.
    pub fn bring_forward_app(&self, pid: u32) -> bool {
        let pid = pid as i32;
        let belongs = |s: &Session| {
            // SAFETY: getpgid has no memory preconditions.
            s.owner.pid == pid
                || s.audio_pid == Some(pid)
                || unsafe { libc::getpgid(s.owner.pid) } == pid
        };
        let found = self
            .hub
            .sessions()
            .iter()
            .filter(|s| s.phase() == Phase::Running && belongs(s))
            .max_by_key(|s| s.id)
            .cloned();
        let Some(session) = found else {
            return false;
        };
        if self.hub.foreground() != Some(session.id) {
            self.hub.bring_forward(session.id);
            log!(
                "session {} ({}) brought to the front from the app library",
                session.id,
                session.app
            );
            self.audio.follow(session);
        }
        true
    }

    /// The session's forwarder ends its stream once it sees the phase.
    fn leave(&self, session: &Session, phase: Phase) {
        self.hub.step_back(session.id);
        self.audio.release(session.id);
        session.set_phase(phase);
    }
}

/// The GPU this openloopd would share images on, as `hello` tells the runtime.
#[cfg(target_os = "macos")]
fn gpu_registry_id() -> u64 {
    MTLCreateSystemDefaultDevice().map_or(0, |device| device.registryID())
}

/// None: no image crosses processes on Linux.
#[cfg(not(target_os = "macos"))]
fn gpu_registry_id() -> u64 {
    0
}

fn owner(peer: &Peer) -> Owner {
    Owner {
        pid: peer.pid,
        pid_version: peer.audit_token.map_or(0, |token| token.pid().1),
    }
}

impl Service for Daemon {
    fn hello(&self, peer: &Peer, hello: &Hello) -> Result<Welcome, Status> {
        log!(
            "{} (pid {}, {}) connected, OpenXR {}.{}",
            hello.application,
            peer.pid,
            if hello.engine.is_empty() {
                "no engine"
            } else {
                &hello.engine
            },
            hello.api_version >> 48,
            (hello.api_version >> 32) & 0xffff
        );
        self.clients().insert(
            owner(peer),
            Client {
                app: hello.application.clone(),
                engine: hello.engine.clone(),
            },
        );
        Ok(Welcome {
            registry_id: self.registry_id,
            boot_id: self.boot_id,
            headset: self.headset_info(),
        })
    }

    fn headset(&self, _peer: &Peer) -> Result<HeadsetInfo, Status> {
        self.headset_info().ok_or(Status::NoHeadset)
    }

    fn create_session(&self, peer: &Peer) -> Result<SessionGrant, Status> {
        let owner = owner(peer);
        let (app, engine) = self
            .clients()
            .get(&owner)
            .map(|c| (c.app.clone(), c.engine.clone()))
            .unwrap_or_default();
        {
            let sessions = self.hub.sessions();
            let mine = sessions.iter().filter(|s| s.owner == owner).count();
            if mine >= SESSIONS_PER_APP || sessions.len() >= SESSIONS {
                return Err(Status::LimitReached);
            }
        }
        let id = self.next_session.fetch_add(1, Ordering::Relaxed);
        let audio_pid = match peer.audit_token {
            Some(token) => Some(token.pid().0),
            // No audit token on Linux: the pid the kernel gave when the runtime connected.
            None if cfg!(target_os = "linux") => Some(peer.pid),
            None => None,
        };
        let session =
            Session::new(id, owner, app, engine, audio_pid, self.boot_id).map_err(|e| {
                log!("cannot make a session region: {e}");
                Status::Failed
            })?;
        let region = session.region().share().map_err(|e| {
            log!("cannot share a session region: {e}");
            Status::Failed
        })?;
        {
            // Under the state lock, so no change on the link thread falls between the first
            // publish and the session joining the list.
            let state = self.stage.headset.state();
            session.reflect_all(&state);
            self.hub.sessions().push(session.clone());
        }
        spawn_forwarder(session.clone(), self.stage.clone(), self.reports.clone());
        log!("session {id} for {} (pid {})", session.app, peer.pid);
        Ok(SessionGrant {
            session: id,
            region,
            app_ready: None,
            compositor_done: None,
        })
    }

    fn begin_session(&self, peer: &Peer, session: u64) -> Status {
        let Some(found) = self.find(peer, session) else {
            return Status::UnknownSession;
        };
        self.hub.bring_forward(session);
        found.set_phase(Phase::Running);
        log!(
            "session {session} ({}) began; its video goes to the headset",
            found.app
        );
        self.audio.follow(found);
        Status::Ok
    }

    fn end_session(&self, peer: &Peer, session: u64) -> Status {
        let Some(found) = self.find(peer, session) else {
            return Status::UnknownSession;
        };
        self.leave(&found, Phase::Ended);
        log!("session {session} ({}) ended", found.app);
        Status::Ok
    }

    fn destroy_session(&self, peer: &Peer, session: u64) -> Status {
        let Some(found) = self.find(peer, session) else {
            return Status::UnknownSession;
        };
        self.remove(&found);
        log!("session {session} ({}) destroyed", found.app);
        Status::Ok
    }

    fn disconnected(&self, peer: &Peer) {
        let owner = owner(peer);
        let client = self.clients().remove(&owner);
        let orphans: Vec<Arc<Session>> = self
            .hub
            .sessions()
            .iter()
            .filter(|s| s.owner == owner)
            .cloned()
            .collect();
        for session in &orphans {
            self.remove(session);
        }
        log!(
            "{} (pid {}) disconnected{}",
            client.map_or("an app".to_owned(), |c| c.app),
            peer.pid,
            match orphans.len() {
                0 => String::new(),
                n => format!("; dropped its {n} session(s)"),
            }
        );
    }
}
