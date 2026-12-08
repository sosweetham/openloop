//! The control API's server: the desktop app's view of `openloopd` and its settings, as one JSON
//! object per line on a user-only Unix socket (`openloop-control`; docs/ARCHITECTURE.md
//! § Control API). It runs on threads of its own and only copies out of what the link, the
//! sessions and the audio path publish, holding each of their locks just long enough to copy.

use std::ffi::CString;
use std::fs;
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::net::TcpStream;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use openloop_control::{
    AppSession, Audio, AudioSource, Headset, Link, Permission, Profile, Request, Response, Route,
    Settings, Status, WifiStatus, read_line, write_line,
};
use openloop_stream::Headset as HeadsetLink;

use crate::adb::{self, Seen, SeenDevices};
use crate::audio::{self, Notes};
use crate::daemon::Hub;
use crate::library::Library;
use crate::log;
use crate::permission::{self, Jobs, Mode};
use crate::process;
use crate::telemetry::{DumpExtras, Telemetry};
use crate::usb::{self, UsbQuest};
use crate::wifi::Wifi;

/// Connections served at once; the app holds one or two.
const CONNECTIONS: usize = 8;
const MAX_LOG_LINES: u32 = 5_000;
/// How far back from the log's end `Log` reads.
const LOG_WINDOW: u64 = 4 << 20;
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Linux's and macOS's interface names are shorter than IFNAMSIZ (16).
const MAX_INTERFACE_NAME: usize = 15;

/// Everything `Status` shows besides the settings, gathered at the time of the request.
#[derive(Clone, Debug, Default)]
pub struct Observed {
    /// adb's devices, while the tunnel keeper follows them.
    pub adb: Option<SeenDevices>,
    pub adb_available: bool,
    pub usb: Vec<UsbQuest>,
    pub usb_network: Option<UsbNetwork>,
    pub link: Option<Link>,
    pub sessions: Vec<AppSession>,
    pub permission: Option<Permission>,
    pub notes: Vec<String>,
}

/// The interface the headset's USB network is on, and the serial of the USB device under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbNetwork {
    pub interface: String,
    pub serial: Option<String>,
}

pub trait Observe: Send + Sync {
    fn observe(&self) -> Observed;
    /// `None` while `openloopd` runs without Wi-Fi.
    fn wifi(&self) -> Option<Arc<Wifi>> {
        None
    }
}

/// The settings a run with `saved` would take, given this run's flags and environment.
pub type Resolve = dyn Fn(&Settings) -> Result<Settings, String> + Send + Sync;

pub struct Control {
    pub running: Settings,
    saved: Mutex<Settings>,
    settings_file: PathBuf,
    resolve: Box<Resolve>,
    started_ms: u64,
    observe: Box<dyn Observe>,
    log_file: Option<PathBuf>,
    /// `None` when this process is not a launchd job, so a run could not be openloopd's own.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    jobs: Option<Jobs>,
    restart: Box<dyn Fn() + Send + Sync>,
    library: Arc<Library>,
    telemetry: Arc<Telemetry>,
}

impl Control {
    /// Stops the app of `session`: through the library when `openloopd` started it (its whole
    /// process group), else that process alone (`stop_process`).
    fn stop_session(&self, session: u64) -> Result<String, String> {
        let found = self
            .observe
            .observe()
            .sessions
            .into_iter()
            .find(|s| s.id == session)
            .ok_or_else(|| format!("Session {session} has ended."))?;
        let pid = found
            .pid
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|&pid| pid > 1 && pid != std::process::id())
            .ok_or_else(|| format!("{} told OpenLoop no process id to stop.", found.app))?;
        let started = self
            .library
            .entries()
            .into_iter()
            .find(|e| e.running && e.pid == Some(pid));
        match started {
            Some(entry) => self.library.stop(&entry.app.id),
            None => stop_process(pid, &found.app, crate::library::STOP_GRACE),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        running: Settings,
        saved: Settings,
        settings_file: PathBuf,
        resolve: Box<Resolve>,
        observe: Box<dyn Observe>,
        log_file: Option<PathBuf>,
        jobs: Option<Jobs>,
        restart: Box<dyn Fn() + Send + Sync>,
        library: Arc<Library>,
        telemetry: Arc<Telemetry>,
    ) -> Control {
        Control {
            running,
            saved: Mutex::new(saved),
            settings_file,
            resolve,
            started_ms: log::unix_ms(),
            observe,
            log_file,
            jobs,
            restart,
            library,
            telemetry,
        }
    }

    /// The settings file as it is now; the last good copy if it cannot be read.
    fn saved(&self) -> Settings {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        if let Ok(now) = openloop_control::load_settings_from(&self.settings_file) {
            *saved = now;
        }
        saved.clone()
    }

    pub fn status(&self) -> Status {
        let observed = self.observe.observe();
        let route = observed.link.as_ref().map(|link| link.route);
        Status {
            protocol: openloop_control::PROTOCOL,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            pid: std::process::id(),
            started_ms: self.started_ms,
            running: Settings {
                telemetry_cache_mb: self.telemetry.cap_mb(),
                ..self.running.clone()
            },
            saved: self.saved(),
            headsets: headsets(&observed, route),
            link: observed.link,
            sessions: {
                let entries = self.library.entries();
                observed
                    .sessions
                    .into_iter()
                    .map(|mut session| {
                        session.app_id = session.pid.and_then(|pid| run_of(&entries, pid));
                        session
                    })
                    .collect()
            },
            audio: Audio {
                source: self.running.audio,
                play_on_mac: self.running.play_on_mac,
                permission: observed.permission.unwrap_or(Permission::Unknown),
                notes: observed.notes,
            },
            adb_available: observed.adb_available,
            apps: self.library.entries(),
        }
    }

    /// The answer to `request`, and whether to restart once it has been sent.
    pub fn handle(&self, request: Request) -> (Response, bool) {
        let response = match request {
            Request::Status => Response::Status(Box::new(self.status())),
            Request::Apply { settings } => self.apply(settings),
            Request::Restart => {
                return (
                    Response::Done {
                        message: "restarting openloopd".into(),
                    },
                    true,
                );
            }
            Request::Log { lines } => match &self.log_file {
                Some(path) => match tail(path, lines.min(MAX_LOG_LINES) as usize) {
                    Ok(lines) => Response::Log { lines },
                    Err(e) => error(format!("cannot read {}: {e}", path.display())),
                },
                None => {
                    error("openloopd's output does not go to a file, so there is no log to read")
                }
            },
            Request::AudioPermission => self.audio_job(Mode::Permission),
            Request::AudioCheck => self.audio_job(Mode::Check),
            Request::RegisterApp { app } => done(self.library.register(app)),
            Request::RemoveApp { id } => done(self.library.remove(&id)),
            Request::LaunchApp { id } => done(
                self.library
                    .launch(&id)
                    .map(|launched| self.library.describe(&id, &launched)),
            ),
            Request::StopApp { id } => done(self.library.stop(&id)),
            Request::StopSession { session } => done(self.stop_session(session)),
            Request::AppIcon { id } => match self.library.icon(&id) {
                Ok(Some(icon)) => Response::Icon {
                    size: icon.size,
                    rgba: icon.rgba.clone(),
                },
                Ok(None) => error(format!("{id} has no icon.")),
                Err(e) => error(e),
            },
            Request::DraftApp { session } => {
                let found = self
                    .observe
                    .observe()
                    .sessions
                    .into_iter()
                    .find(|s| s.id == session);
                match found.and_then(|s| Some((u32::try_from(s.pid?).ok()?, s.app))) {
                    None => error(format!("Session {session} has ended.")),
                    Some((pid, name)) => {
                        let taken: Vec<String> = self
                            .library
                            .entries()
                            .into_iter()
                            .map(|e| e.app.id)
                            .collect();
                        match process::draft(pid, &name, &taken) {
                            Ok(app) => Response::Draft { app },
                            Err(e) => error(e),
                        }
                    }
                }
            }
            Request::TelemetryCatalog => Response::TelemetryCatalog {
                tracks: self.telemetry.tracks(),
                series: self.telemetry.series(),
            },
            Request::Telemetry {
                since,
                series,
                max_points,
            } => Response::Telemetry(Box::new(self.telemetry.query(
                since,
                series.as_deref(),
                max_points,
            ))),
            Request::TelemetryUsage => Response::TelemetryUsage(self.telemetry.usage()),
            Request::TelemetryExport {
                from_ms,
                to_ms,
                format,
                path,
                series,
            } => written(
                self.telemetry
                    .export(from_ms, to_ms, format, &path, series.as_deref()),
            ),
            Request::TelemetryClear => done(self.telemetry.clear()),
            Request::TelemetryDump {
                from_ms,
                to_ms,
                path,
            } => {
                let extras = DumpExtras {
                    status: serde_json::to_value(self.status()).unwrap_or_default(),
                    settings_file: self.settings_file.clone(),
                    log_file: self.log_file.clone(),
                };
                written(self.telemetry.dump(from_ms, to_ms, &path, &extras))
            }
            Request::WifiStatus => self.wifi(|wifi| Ok(wifi.warning())),
            Request::WifiPair { key } => self.wifi(|wifi| wifi.pair(key.as_deref())),
            Request::WifiForget { key } => self.wifi(|wifi| wifi.forget(&key)),
        };
        (response, false)
    }

    fn wifi(&self, act: impl FnOnce(&Wifi) -> Result<String, String>) -> Response {
        let Some(wifi) = self.observe.wifi() else {
            return Response::Wifi {
                status: WifiStatus::default(),
                message: "Wi-Fi is off: --no-wifi, OPENLOOP_WIFI=off or the settings' wifi turn \
                          it off, and an instance on any USB port but 47800 runs without it"
                    .into(),
            };
        };
        match act(&wifi) {
            Ok(message) => Response::Wifi {
                status: wifi.status(),
                message,
            },
            Err(e) => error(e),
        }
    }

    fn apply(&self, settings: Settings) -> Response {
        if let Err(e) = validate(&settings) {
            return error(e);
        }
        let next = match (self.resolve)(&settings) {
            Ok(next) => next,
            Err(e) => return error(e),
        };
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(e) = openloop_control::save_settings_to(&self.settings_file, &settings) {
            return error(format!("cannot save {}: {e}", self.settings_file.display()));
        }
        self.telemetry.set_cap_mb(settings.telemetry_cache_mb);
        *saved = settings;
        log!("settings saved to {}", self.settings_file.display());
        // The telemetry cap is in effect already; every other setting takes effect at the next
        // start, and flags given at launch still win then.
        let next = Settings {
            telemetry_cache_mb: self.running.telemetry_cache_mb,
            ..next
        };
        Response::Applied {
            restart_needed: next != self.running,
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn audio_job(&self, mode: Mode) -> Response {
        error(permission::unsupported(mode))
    }

    #[cfg(target_os = "macos")]
    fn audio_job(&self, mode: Mode) -> Response {
        let command = match mode {
            Mode::Permission => "scripts/openloopd.sh audio-permission",
            Mode::Check => "scripts/openloopd.sh audio-check",
        };
        let Some(jobs) = &self.jobs else {
            return error(format!(
                "this openloopd is not a launchd job, so a run it started would not be its own; \
                 run `{command}` at the Mac"
            ));
        };
        log!("control: starting {command} as a launchd job");
        match permission::submit(jobs, mode) {
            Ok(message) => {
                log!("control: {command}: {message}");
                Response::Done { message }
            }
            Err(message) => {
                log!("control: {command}: {message}");
                error(message)
            }
        }
    }

    pub fn restart(&self) {
        (self.restart)();
    }
}

/// Asks process `pid` (named `name`), which `openloopd` did not start, to quit: SIGTERM now,
/// SIGKILL after `grace` if the same executable still runs under that pid. Only that process is
/// signalled, never its group, which may hold the shell or terminal that started it.
fn stop_process(pid: u32, name: &str, grace: Duration) -> Result<String, String> {
    let executable = crate::process::executable(pid);
    // SAFETY: kill has no memory preconditions.
    if unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } != 0 {
        return Err(format!(
            "Cannot stop {name} (pid {pid}): {}",
            io::Error::last_os_error()
        ));
    }
    log!("asked {name} (pid {pid}) to quit");
    let label = name.to_owned();
    let watch = thread::Builder::new()
        .name("openloopd-stop".into())
        .spawn(move || {
            thread::sleep(grace);
            // A pid reused by another program in the meantime is left alone.
            if executable.is_some() && crate::process::executable(pid) == executable {
                // SAFETY: as above.
                unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
                log!(
                    "{label} (pid {pid}) did not quit within {} s; killed it",
                    grace.as_secs()
                );
            }
        });
    if let Err(e) = watch {
        log!("cannot watch pid {pid} quit: {e}");
    }
    Ok(format!("Asked {name} (pid {pid}) to quit."))
}

fn done(result: Result<String, String>) -> Response {
    match result {
        Ok(message) => Response::Done { message },
        Err(message) => Response::Error { message },
    }
}

fn written(result: Result<(PathBuf, u64), String>) -> Response {
    match result {
        Ok((path, bytes)) => Response::Written { path, bytes },
        Err(message) => Response::Error { message },
    }
}

fn error(message: impl Into<String>) -> Response {
    Response::Error {
        message: message.into(),
    }
}

pub fn validate(settings: &Settings) -> Result<(), String> {
    if settings.telemetry_cache_mb > openloop_control::MAX_TELEMETRY_CACHE_MB {
        return Err(format!(
            "the telemetry cache can be at most {} MB",
            openloop_control::MAX_TELEMETRY_CACHE_MB
        ));
    }
    if settings.usb_port == 0 {
        return Err(
            "the USB port cannot be 0: the headset could not find a port the kernel picks".into(),
        );
    }
    if let Some(name) = &settings.ncm_interface
        && (name.is_empty()
            || name.len() > MAX_INTERFACE_NAME
            || !name.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(format!(
            "{name:?} is not an interface name (letters and digits, at most \
             {MAX_INTERFACE_NAME})"
        ));
    }
    Ok(())
}

/// Every headset the Mac sees: Quests on USB, with what adb says of the same serial, then the
/// devices only adb sees (over Wi-Fi, or another vendor's). The USB network goes on the headset
/// whose serial it is under, else on the only Quest on USB, else on an entry of its own.
pub fn headsets(observed: &Observed, route: Option<Route>) -> Vec<Headset> {
    let none = SeenDevices::default();
    let adb = observed.adb.as_ref().unwrap_or(&none);
    let mut out: Vec<(Option<String>, Headset)> = observed
        .usb
        .iter()
        .map(|quest| {
            (
                quest.serial.clone(),
                Headset {
                    model: quest.product.clone(),
                    ..Headset::default()
                },
            )
        })
        .collect();
    for device in &adb.devices {
        let entry = match out
            .iter_mut()
            .position(|(serial, _)| serial.as_deref() == Some(&device.serial))
        {
            Some(at) => &mut out[at].1,
            None => {
                out.push((Some(device.serial.clone()), Headset::default()));
                &mut out.last_mut().expect("just pushed").1
            }
        };
        entry.serial = Some(device.serial.clone());
        entry.adb_state = Some(device.state.clone());
        entry.tunnelled = adb.tunnelled.contains(&device.serial);
        if entry.model.is_none() {
            entry.model = device.model.clone();
        }
    }
    if let Some(network) = &observed.usb_network {
        let on_usb = observed.usb.len();
        let at = network
            .serial
            .as_ref()
            .and_then(|wanted| {
                out.iter()
                    .position(|(serial, _)| serial.as_ref() == Some(wanted))
            })
            .or((on_usb == 1).then_some(0));
        let entry = match at {
            Some(at) => &mut out[at].1,
            None => {
                out.push((network.serial.clone(), Headset::default()));
                &mut out.last_mut().expect("just pushed").1
            }
        };
        entry.usb_network_interface = Some(network.interface.clone());
    }
    let mut headsets: Vec<Headset> = out.into_iter().map(|(_, headset)| headset).collect();
    // The link does not say which device it came from: over USB networking it is the headset
    // the network is on; over adb, where every tunnel lands on the same listener, it is the
    // only tunnelled headset, else the only headset, and otherwise none is marked.
    let linked = match route {
        Some(Route::UsbNetwork) => headsets
            .iter()
            .position(|h| h.usb_network_interface.is_some()),
        Some(Route::Adb) => only(&headsets, |h| h.tunnelled).or(only(&headsets, |_| true)),
        Some(Route::Wifi) | None => None,
    };
    if let Some(at) = linked {
        headsets[at].linked = true;
    }
    headsets
}

fn only(headsets: &[Headset], pick: impl Fn(&Headset) -> bool) -> Option<usize> {
    let mut found = headsets.iter().enumerate().filter(|(_, h)| pick(h));
    match (found.next(), found.next()) {
        (Some((at, _)), None) => Some(at),
        _ => None,
    }
}

/// The last `lines` lines of the file at `path`.
fn tail(path: &Path, lines: usize) -> io::Result<Vec<String>> {
    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(LOG_WINDOW);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut all: Vec<&str> = text.lines().collect();
    if start > 0 && !all.is_empty() {
        // The window began inside a line.
        all.remove(0);
    }
    let from = all.len().saturating_sub(lines);
    Ok(all[from..].iter().map(|line| (*line).to_owned()).collect())
}

/// What `openloopd` itself observes.
pub struct Live {
    pub hub: Arc<Hub>,
    pub headset: Arc<HeadsetLink>,
    /// `None` while adb is left alone.
    pub adb: Option<Arc<Seen>>,
    /// Whether to look at the Mac's real USB and adb server: only for an instance on the
    /// headset's real port, so a test instance never does.
    pub hardware: bool,
    pub usb_network: Option<Arc<Mutex<Option<String>>>>,
    pub permission: Option<audio::Permission>,
    pub notes: Arc<Notes>,
    pub wifi: Option<Arc<Wifi>>,
}

impl Observe for Live {
    fn wifi(&self) -> Option<Arc<Wifi>> {
        self.wifi.clone()
    }

    fn observe(&self) -> Observed {
        let link = self.link();
        let interface = self.usb_network.as_ref().and_then(|current| {
            current
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        });
        let adb = self.adb.as_ref().map(|seen| seen.devices());
        let adb_available = match &self.adb {
            Some(seen) => seen.available.load(Ordering::Acquire),
            None => {
                self.hardware
                    && TcpStream::connect_timeout(
                        &adb::server_address(),
                        Duration::from_millis(200),
                    )
                    .is_ok()
            }
        };
        Observed {
            adb,
            adb_available,
            usb: if self.hardware {
                usb::quests()
            } else {
                Vec::new()
            },
            usb_network: interface.map(|interface| UsbNetwork {
                serial: usb::serial_under(&interface),
                interface,
            }),
            link,
            sessions: self
                .hub
                .session_views()
                .into_iter()
                .map(|s| AppSession {
                    id: s.id,
                    app: s.app,
                    engine: s.engine,
                    pid: Some(s.pid),
                    foreground: s.foreground,
                    phase: s.phase.name().to_owned(),
                    app_id: None,
                })
                .collect(),
            permission: self.permission.as_ref().map(|p| match p.blocked_reason() {
                Some(reason) => Permission::Blocked { reason },
                None if p.granted() => Permission::Granted,
                None => Permission::Unknown,
            }),
            notes: self.notes.list(),
        }
    }
}

impl Live {
    fn link(&self) -> Option<Link> {
        let (route, greeted, tracking, synced, profile, video) = {
            let state = self.headset.state();
            let route = state.route?;
            (
                route,
                state.greeted(),
                state.connected(),
                state.clock.is_synced(),
                state.greeted().then(|| state.profile.clone()).flatten(),
                state.video_size,
            )
        };
        Some(Link {
            route: match route {
                openloop_stream::Route::Adb => Route::Adb,
                openloop_stream::Route::UsbNetwork => Route::UsbNetwork,
                openloop_stream::Route::Wifi => Route::Wifi,
            },
            since_ms: self.hub.linked_ms(),
            greeted,
            tracking,
            synced,
            profile: profile.map(|p| Profile {
                name: p.name,
                eye_size: [p.eye_width, p.eye_height],
                refresh_rate: p.refresh_rate,
                refresh_rates: p.refresh_rates,
                interaction_profile: p.interaction_profile,
                supports_hevc: p.supports_hevc,
                audio_sample_rate: p.audio_sample_rate,
                audio_channels: p.audio_channels,
            }),
            // Both eyes side by side.
            video_size: video.map(|(width, height)| [width / 2, height]),
        })
    }
}

/// The listening socket; unlinked when dropped.
pub struct Server {
    path: PathBuf,
}

impl Server {
    /// Listens at `path` and serves `control` there on threads of its own. A socket file that
    /// answers belongs to another `openloopd` and is left alone; one that does not is stale.
    pub fn start(control: Arc<Control>, path: PathBuf) -> io::Result<Server> {
        if let Some(dir) = path.parent()
            && !dir.exists()
        {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_socket() => {
                if UnixStream::connect(&path).is_ok() {
                    return Err(io::Error::new(
                        ErrorKind::AddrInUse,
                        "another openloopd serves it",
                    ));
                }
                fs::remove_file(&path)?;
            }
            Ok(_) => {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    "something other than a socket is there",
                ));
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        // Bound under a temporary name and made the user's alone before it takes its real one,
        // so no other user can ever connect to it.
        let mut partial = path.clone().into_os_string();
        partial.push(format!(".{}", std::process::id()));
        let partial = PathBuf::from(partial);
        let _ = fs::remove_file(&partial);
        let listener = UnixListener::bind(&partial)?;
        let placed = fs::set_permissions(&partial, fs::Permissions::from_mode(0o600))
            .and_then(|()| fs::rename(&partial, &path));
        if let Err(e) = placed {
            let _ = fs::remove_file(&partial);
            return Err(e);
        }
        remember_for_signals(&path);
        let active = Arc::new(AtomicUsize::new(0));
        thread::Builder::new()
            .name("openloopd-control".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { continue };
                    if active.fetch_add(1, Ordering::AcqRel) >= CONNECTIONS {
                        active.fetch_sub(1, Ordering::AcqRel);
                        continue;
                    }
                    let (control, active) = (control.clone(), active.clone());
                    let spawned = thread::Builder::new()
                        .name("openloopd-control-client".into())
                        .spawn(move || {
                            serve(&control, stream);
                            active.fetch_sub(1, Ordering::AcqRel);
                        });
                    if let Err(e) = spawned {
                        log!("control: cannot start a connection's thread: {e}");
                    }
                }
            })?;
        Ok(Server { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn serve(control: &Control, stream: UnixStream) {
    if !same_user(&stream) {
        return;
    }
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let Ok(reading) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reading);
    let mut writer = stream;
    loop {
        let (response, restart) = match read_line::<Request>(&mut reader) {
            Ok(Some(request)) => control.handle(request),
            Ok(None) => return,
            Err(e) if e.kind() == ErrorKind::InvalidData => {
                (error(format!("not a request: {e}")), false)
            }
            Err(_) => return,
        };
        // write_line flushes, and a Unix socket's write returns once the kernel holds the bytes,
        // so the answer to Restart reaches the client even though the process exits next.
        let written = write_line(&mut writer, &response);
        if restart {
            let _ = writer.shutdown(std::net::Shutdown::Write);
            control.restart();
        }
        if written.is_err() {
            return;
        }
    }
}

/// The socket's permissions already keep other users out; this checks the peer as well.
#[cfg(target_os = "macos")]
fn same_user(stream: &UnixStream) -> bool {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: a connected socket and valid out pointers.
    let read = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0;
    // SAFETY: geteuid has no preconditions.
    read && uid == unsafe { libc::geteuid() }
}

/// The socket's permissions already keep other users out; this checks the peer as well.
#[cfg(target_os = "linux")]
fn same_user(stream: &UnixStream) -> bool {
    // SAFETY: an out struct the kernel fills.
    let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: a connected socket and an out buffer of `len` bytes.
    let read = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &mut len,
        )
    } == 0;
    // SAFETY: geteuid has no preconditions.
    read && credentials.uid == unsafe { libc::geteuid() }
}

static SOCKET: OnceLock<CString> = OnceLock::new();

fn remember_for_signals(path: &Path) {
    if let Ok(path) = CString::new(path.as_os_str().as_bytes()) {
        let _ = SOCKET.set(path);
    }
}

/// On SIGTERM (`launchctl bootout`, `kickstart -k`, `systemctl stop`), removes the socket, then
/// dies of the signal as before.
pub fn unlink_on_terminate() {
    extern "C" fn terminated(signal: libc::c_int) {
        // SAFETY: unlink, signal and raise are async-signal-safe; the path was set before the
        // handler was installed and is never changed.
        unsafe {
            if let Some(path) = SOCKET.get() {
                libc::unlink(path.as_ptr());
            }
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
    // SAFETY: installs a handler that only makes async-signal-safe calls.
    unsafe {
        libc::signal(
            libc::SIGTERM,
            terminated as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
    }
}

/// The file this process's stderr goes to (systemd's `StandardError=append:`), if it is one.
#[cfg(target_os = "linux")]
pub fn stderr_file() -> Option<PathBuf> {
    let path = fs::read_link("/proc/self/fd/2").ok()?;
    fs::metadata(&path)
        .is_ok_and(|m| m.is_file())
        .then_some(path)
}

/// The file this process's stderr goes to (launchd's `StandardErrorPath`), if it is one.
#[cfg(target_os = "macos")]
pub fn stderr_file() -> Option<PathBuf> {
    let mut buffer = [0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH fills a buffer of at least MAXPATHLEN bytes.
    let got = unsafe { libc::fcntl(libc::STDERR_FILENO, libc::F_GETPATH, buffer.as_mut_ptr()) };
    if got == -1 {
        return None;
    }
    let end = buffer.iter().position(|&b| b == 0)?;
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..end]));
    fs::metadata(&path)
        .is_ok_and(|m| m.is_file())
        .then_some(path)
}

pub fn source(source: audio::Source) -> AudioSource {
    match source {
        audio::Source::Tap => AudioSource::Tap,
        audio::Source::Synthetic => AudioSource::Synthetic,
        audio::Source::Off => AudioSource::Off,
    }
}

/// The registered app the process `pid` is a run of: one `openloopd` started (the pid or its
/// process group, which every launched app leads), else one whose executable it runs.
fn run_of(entries: &[openloop_control::AppEntry], pid: i32) -> Option<String> {
    let pid = u32::try_from(pid).ok()?;
    // SAFETY: getpgid only reads the process table.
    let group = u32::try_from(unsafe { libc::getpgid(pid as libc::pid_t) }).ok();
    let launched = entries
        .iter()
        .find(|e| e.running && e.pid.is_some_and(|p| p == pid || Some(p) == group));
    if let Some(entry) = launched {
        return Some(entry.app.id.clone());
    }
    let running = std::fs::canonicalize(process::executable(pid)?).ok()?;
    entries
        .iter()
        .find(|e| process::runs(&e.app, &running))
        .map(|e| e.app.id.clone())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use openloop_control::call_at;

    use super::*;
    use crate::adb::Device;

    fn quest(serial: &str) -> UsbQuest {
        UsbQuest {
            serial: Some(serial.into()),
            product: Some("Quest 3".into()),
        }
    }

    fn device(serial: &str, state: &str) -> Device {
        Device {
            serial: serial.into(),
            state: state.into(),
            model: Some("Quest_3 from adb".into()),
        }
    }

    #[test]
    fn a_quest_seen_by_usb_and_adb_is_one_headset() {
        let observed = Observed {
            adb: Some(SeenDevices {
                devices: vec![device("Q1", "device"), device("PHONE", "unauthorized")],
                tunnelled: vec!["Q1".into()],
            }),
            usb: vec![quest("Q1")],
            usb_network: Some(UsbNetwork {
                interface: "en9".into(),
                serial: Some("Q1".into()),
            }),
            ..Observed::default()
        };
        let headsets = headsets(&observed, Some(Route::UsbNetwork));
        assert_eq!(
            headsets,
            [
                Headset {
                    serial: Some("Q1".into()),
                    adb_state: Some("device".into()),
                    model: Some("Quest 3".into()),
                    tunnelled: true,
                    usb_network_interface: Some("en9".into()),
                    linked: true,
                },
                Headset {
                    serial: Some("PHONE".into()),
                    adb_state: Some("unauthorized".into()),
                    model: Some("Quest_3 from adb".into()),
                    ..Headset::default()
                },
            ]
        );
    }

    #[test]
    fn a_quest_without_adb_keeps_no_serial() {
        let observed = Observed {
            usb: vec![quest("Q1")],
            usb_network: Some(UsbNetwork {
                interface: "en9".into(),
                serial: None,
            }),
            ..Observed::default()
        };
        let headsets = headsets(&observed, None);
        assert_eq!(headsets.len(), 1);
        assert_eq!(headsets[0].serial, None, "the serial shown is adb's");
        assert_eq!(headsets[0].usb_network_interface.as_deref(), Some("en9"));
        assert!(!headsets[0].linked);
    }

    #[test]
    fn an_adb_link_is_marked_only_where_it_can_be_told() {
        let two = Observed {
            adb: Some(SeenDevices {
                devices: vec![device("Q1", "device"), device("Q2", "device")],
                tunnelled: vec!["Q1".into(), "Q2".into()],
            }),
            ..Observed::default()
        };
        assert!(headsets(&two, Some(Route::Adb)).iter().all(|h| !h.linked));

        let one_tunnelled = Observed {
            adb: Some(SeenDevices {
                devices: vec![device("Q1", "device"), device("Q2", "offline")],
                tunnelled: vec!["Q1".into()],
            }),
            ..Observed::default()
        };
        let marked: Vec<bool> = headsets(&one_tunnelled, Some(Route::Adb))
            .iter()
            .map(|h| h.linked)
            .collect();
        assert_eq!(marked, [true, false]);

        let one = Observed {
            usb: vec![quest("Q1")],
            ..Observed::default()
        };
        assert!(headsets(&one, Some(Route::Adb))[0].linked);
    }

    #[test]
    fn a_usb_network_under_no_known_quest_is_its_own_entry() {
        let observed = Observed {
            usb: vec![quest("Q1"), quest("Q2")],
            usb_network: Some(UsbNetwork {
                interface: "lo0".into(),
                serial: None,
            }),
            ..Observed::default()
        };
        let headsets = headsets(&observed, Some(Route::UsbNetwork));
        assert_eq!(headsets.len(), 3);
        assert!(headsets[2].linked);
        assert_eq!(headsets[2].usb_network_interface.as_deref(), Some("lo0"));
    }

    #[test]
    fn settings_are_checked_before_they_are_saved() {
        assert!(validate(&Settings::default()).is_ok());
        for bad in [
            Settings {
                usb_port: 0,
                ..Settings::default()
            },
            Settings {
                ncm_interface: Some("en0; rm".into()),
                ..Settings::default()
            },
            Settings {
                ncm_interface: Some(String::new()),
                ..Settings::default()
            },
            Settings {
                telemetry_cache_mb: openloop_control::MAX_TELEMETRY_CACHE_MB + 1,
                ..Settings::default()
            },
        ] {
            assert!(validate(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_log_tail_is_whole_lines() {
        let dir = temp_dir("tail");
        let path = dir.join("log");
        fs::write(&path, "one\ntwo\nthree\n").unwrap();
        assert_eq!(tail(&path, 2).unwrap(), ["two", "three"]);
        assert_eq!(tail(&path, 10).unwrap(), ["one", "two", "three"]);
        assert!(tail(&path, 0).unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_process_openloopd_did_not_start_is_asked_to_quit_then_killed() {
        use std::os::unix::process::ExitStatusExt;
        // Quits on SIGTERM.
        let mut polite = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        stop_process(polite.id(), "sleep", Duration::from_secs(5)).unwrap();
        assert_eq!(polite.wait().unwrap().signal(), Some(libc::SIGTERM));
        // Ignores SIGTERM, so is killed once the grace is up.
        let mut stubborn = std::process::Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; while :; do sleep 0.05; done"])
            .spawn()
            .unwrap();
        thread::sleep(Duration::from_millis(200));
        stop_process(stubborn.id(), "sh", Duration::from_millis(300)).unwrap();
        assert_eq!(stubborn.wait().unwrap().signal(), Some(libc::SIGKILL));
    }

    struct Fixed(Observed);

    impl Observe for Fixed {
        fn observe(&self) -> Observed {
            self.0.clone()
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("olc-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `resolve` as `openloopd` does it, with a `--audio synthetic` flag given at launch.
    fn synthetic_flag(saved: &Settings) -> Result<Settings, String> {
        Ok(Settings {
            audio: AudioSource::Synthetic,
            ..saved.clone()
        })
    }

    #[test]
    fn every_request_is_answered_on_the_socket() {
        let dir = temp_dir("server");
        let socket = dir.join("control.sock");
        let settings_file = dir.join("settings.json");
        let log_file = dir.join("openloopd.log");
        fs::write(&log_file, "first\nsecond\nthird\n").unwrap();
        let running = synthetic_flag(&Settings::default()).unwrap();
        let restarted = Arc::new(AtomicBool::new(false));
        let control = Arc::new(Control::new(
            running.clone(),
            Settings::default(),
            settings_file.clone(),
            Box::new(synthetic_flag),
            Box::new(Fixed(Observed {
                usb: vec![quest("Q1")],
                ..Observed::default()
            })),
            Some(log_file),
            None,
            Box::new({
                let restarted = restarted.clone();
                move || restarted.store(true, Ordering::Release)
            }),
            Library::start(
                dir.join("apps.json"),
                crate::launch::Launcher {
                    logs: dir.join("logs"),
                    runtime: None,
                    manifest_dir: dir.clone(),
                    service: None,
                },
                Arc::new(Hub::default()),
                openloop_stream::Headset::detached(),
            ),
            crate::telemetry::Telemetry::new(crate::telemetry::Config {
                dir: dir.join("telemetry"),
                cap_mb: openloop_control::DEFAULT_TELEMETRY_CACHE_MB,
                app_logs: dir.join("logs"),
                reports: dir.join("sessions"),
            }),
        ));
        let server = Server::start(control.clone(), socket.clone()).unwrap();
        let mode = fs::metadata(&socket).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "only the user can open the socket");
        assert!(
            Server::start(control.clone(), socket.clone()).is_err(),
            "a socket that answers is another openloopd's"
        );

        let Response::Status(status) = call_at(&socket, &Request::Status).unwrap() else {
            panic!("no status");
        };
        assert_eq!(status.running, running);
        assert_eq!(status.saved, Settings::default());
        assert_eq!(status.headsets.len(), 1);
        assert_eq!(status.audio.permission, Permission::Unknown);
        assert_eq!(status.audio.source, AudioSource::Synthetic);

        let wanted = Settings {
            play_on_mac: true,
            ..Settings::default()
        };
        let applied = call_at(
            &socket,
            &Request::Apply {
                settings: wanted.clone(),
            },
        )
        .unwrap();
        assert_eq!(
            applied,
            Response::Applied {
                restart_needed: true
            }
        );
        assert_eq!(
            openloop_control::load_settings_from(&settings_file).unwrap(),
            wanted
        );
        let back = call_at(
            &socket,
            &Request::Apply {
                settings: Settings {
                    audio: AudioSource::Off,
                    ..Settings::default()
                },
            },
        )
        .unwrap();
        assert_eq!(
            back,
            Response::Applied {
                restart_needed: false
            },
            "the flag decides the audio source, so saving another needs no restart"
        );
        let refused = call_at(
            &socket,
            &Request::Apply {
                settings: Settings {
                    usb_port: 0,
                    ..Settings::default()
                },
            },
        )
        .unwrap();
        assert!(matches!(refused, Response::Error { .. }), "{refused:?}");
        let capped = call_at(
            &socket,
            &Request::Apply {
                settings: Settings {
                    audio: AudioSource::Off,
                    telemetry_cache_mb: 7,
                    ..Settings::default()
                },
            },
        )
        .unwrap();
        assert_eq!(
            capped,
            Response::Applied {
                restart_needed: false
            },
            "the telemetry cap applies at once"
        );
        let Response::Status(status) = call_at(&socket, &Request::Status).unwrap() else {
            panic!("no status");
        };
        assert_eq!(status.running.telemetry_cache_mb, 7);
        let Response::TelemetryUsage(usage) = call_at(&socket, &Request::TelemetryUsage).unwrap()
        else {
            panic!("no usage");
        };
        assert_eq!(usage.cap_mb, 7);
        assert_eq!(usage.dir, dir.join("telemetry"));

        assert_eq!(
            call_at(&socket, &Request::Log { lines: 2 }).unwrap(),
            Response::Log {
                lines: vec!["second".into(), "third".into()]
            }
        );
        let app = openloop_control::RegisteredApp {
            id: "true".into(),
            name: "True".into(),
            launch: openloop_control::Launch::Command {
                program: "/usr/bin/true".into(),
                args: vec![],
                cwd: None,
                env: vec![],
            },
            icon: None,
            openloop_runtime: false,
        };
        assert!(matches!(
            call_at(&socket, &Request::RegisterApp { app: app.clone() }).unwrap(),
            Response::Done { .. }
        ));
        let Response::Status(status) = call_at(&socket, &Request::Status).unwrap() else {
            panic!("no status");
        };
        assert_eq!(status.apps.len(), 1);
        assert_eq!(status.apps[0].app, app);
        assert!(matches!(
            call_at(&socket, &Request::AppIcon { id: "true".into() }).unwrap(),
            Response::Error { .. }
        ));
        for request in [Request::AudioPermission, Request::AudioCheck] {
            let Response::Error { message } = call_at(&socket, &request).unwrap() else {
                panic!("a process that is not a launchd job never starts an audio run");
            };
            if cfg!(target_os = "macos") {
                assert!(message.contains("scripts/openloopd.sh audio-"), "{message}");
            } else {
                assert!(message.contains("Linux asks no permission"), "{message}");
            }
        }

        let mut stream = UnixStream::connect(&socket).unwrap();
        io::Write::write_all(&mut stream, b"{\"request\":\"dance\"}\n").unwrap();
        let answer: Option<Response> =
            read_line(&mut BufReader::new(stream.try_clone().unwrap())).unwrap();
        assert!(matches!(answer, Some(Response::Error { .. })), "{answer:?}");
        write_line(&mut stream, &Request::Status).unwrap();
        let answer: Option<Response> = read_line(&mut BufReader::new(stream)).unwrap();
        assert!(
            matches!(answer, Some(Response::Status(_))),
            "a bad line does not end the connection"
        );

        assert!(matches!(
            call_at(&socket, &Request::Restart).unwrap(),
            Response::Done { .. }
        ));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !restarted.load(Ordering::Acquire) {
            assert!(std::time::Instant::now() < deadline, "never restarted");
            thread::sleep(Duration::from_millis(10));
        }

        drop(server);
        assert!(!socket.exists(), "the socket goes with the server");
        let _ = fs::remove_dir_all(dir);
    }
}
