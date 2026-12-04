//! A stand-in for openloopd's control socket, for working on the app without a daemon or a
//! headset. It cycles through the states the app has to show, or holds one:
//!
//!   OPENLOOP_CONTROL_SOCKET=/tmp/openloop-mock/control.sock \
//!     cargo run -p openloop-app --example mock_openloopd -- [--state <name>] [--period <s>]
//!
//! States: no-daemon, no-headset, unauthorized, linked-adb, linked-usb. It refuses to start
//! without OPENLOOP_CONTROL_SOCKET, so it never takes the installed openloopd's socket. Its app
//! library lives in memory, starts with two apps and launches nothing. Its telemetry is
//! synthetic (`mock_openloopd/telemetry.rs`); exports and dumps are real files, written where
//! the app asks.

use std::env;
use std::io::{self, BufReader};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path = "mock_openloopd/telemetry.rs"]
mod telemetry;

use openloop_control::{
    self as ctl, AppEntry, AppSession, Audio, AudioSource, Headset, Launch, Link, Permission,
    Profile, RegisteredApp, Request, Response, Route, Settings, Status,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scene {
    NoDaemon,
    NoHeadset,
    Unauthorized,
    LinkedAdb,
    LinkedUsb,
}

const SCENES: [(Scene, &str); 5] = [
    (Scene::NoDaemon, "no-daemon"),
    (Scene::NoHeadset, "no-headset"),
    (Scene::Unauthorized, "unauthorized"),
    (Scene::LinkedAdb, "linked-adb"),
    (Scene::LinkedUsb, "linked-usb"),
];

/// How long a restart keeps the socket closed.
const RESTART_GAP: Duration = Duration::from_millis(1500);

struct Daemon {
    pid: u32,
    started_ms: u64,
    running: Settings,
    saved: Settings,
    permission: Permission,
    notes: Vec<String>,
    down_until: Option<Instant>,
    apps: Vec<AppEntry>,
    next_pid: u32,
    telemetry: telemetry::Telemetry,
}

/// The icons' side, as openloopd sends them.
const ICON_SIZE: u16 = 128;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn main() -> ExitCode {
    let Some(socket) = env::var_os(ctl::SOCKET_VAR).map(PathBuf::from) else {
        eprintln!(
            "set {} to a scratch path (never openloopd's own socket)",
            ctl::SOCKET_VAR
        );
        return ExitCode::FAILURE;
    };
    let mut held = None;
    let mut period = Duration::from_secs(6);
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--state", Some(name)) => match SCENES.iter().find(|(_, n)| *n == name) {
                Some((scene, _)) => held = Some(*scene),
                None => {
                    eprintln!("unknown state {name}");
                    return ExitCode::FAILURE;
                }
            },
            ("--period", Some(secs)) => match secs.parse() {
                Ok(secs) => period = Duration::from_secs_f64(secs),
                Err(_) => {
                    eprintln!("--period takes seconds");
                    return ExitCode::FAILURE;
                }
            },
            _ => {
                eprintln!("usage: mock_openloopd [--state <name>] [--period <seconds>]");
                return ExitCode::FAILURE;
            }
        }
    }
    match serve(&socket, held, period) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mock_openloopd: {e}");
            ExitCode::FAILURE
        }
    }
}

fn serve(socket: &Path, held: Option<Scene>, period: Duration) -> io::Result<()> {
    if let Some(dir) = socket.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut daemon = Daemon {
        pid: 40_000 + std::process::id() % 10_000,
        started_ms: now_ms() - 3 * 60 * 60 * 1000 - 12 * 60 * 1000,
        running: Settings::default(),
        saved: Settings::default(),
        permission: Permission::Unknown,
        notes: vec!["no app in front: audio waits".into()],
        down_until: None,
        apps: library(),
        next_pid: 52_000,
        telemetry: telemetry::Telemetry::new(
            now_ms(),
            telemetry_scene(held.unwrap_or(Scene::LinkedUsb)),
            socket.with_file_name("telemetry"),
        ),
    };
    let start = Instant::now();
    let mut listener: Option<UnixListener> = None;
    let mut last = None;
    loop {
        let scene = held.unwrap_or_else(|| {
            let step = (start.elapsed().as_secs_f64() / period.as_secs_f64()) as usize;
            SCENES[step % SCENES.len()].0
        });
        let cap_mb = daemon.running.telemetry_cache_mb;
        daemon
            .telemetry
            .advance(now_ms(), telemetry_scene(scene), cap_mb);
        if last != Some(scene) {
            eprintln!("mock_openloopd: {scene:?}");
            last = Some(scene);
        }
        let restarting = daemon.down_until.is_some_and(|t| Instant::now() < t);
        if scene == Scene::NoDaemon || restarting {
            if listener.take().is_some() {
                let _ = std::fs::remove_file(socket);
            }
            thread::sleep(Duration::from_millis(100));
            continue;
        }
        let bound = match &listener {
            Some(l) => l,
            None => {
                let _ = std::fs::remove_file(socket);
                let l = UnixListener::bind(socket)?;
                l.set_nonblocking(true)?;
                listener.insert(l)
            }
        };
        match bound.accept() {
            Ok((stream, _)) => {
                if let Err(e) = answer(stream, scene, &mut daemon) {
                    eprintln!("mock_openloopd: {e}");
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20))
            }
            Err(e) => return Err(e),
        }
    }
}

fn answer(stream: UnixStream, scene: Scene, daemon: &mut Daemon) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    let mut writer = stream.try_clone()?;
    let Some(request) = ctl::read_line::<Request>(&mut BufReader::new(stream))? else {
        return Ok(());
    };
    if !matches!(
        request,
        Request::Status | Request::Telemetry { .. } | Request::TelemetryUsage
    ) {
        eprintln!("mock_openloopd: {request:?}");
    }
    let response = match request {
        Request::Status => Response::Status(Box::new(status(scene, daemon))),
        Request::Apply { settings }
            if settings.telemetry_cache_mb > ctl::MAX_TELEMETRY_CACHE_MB =>
        {
            error(format!(
                "The telemetry cache can be at most {} MB.",
                ctl::MAX_TELEMETRY_CACHE_MB
            ))
        }
        Request::Apply { settings } => {
            // Audio and the telemetry cap follow at once; the listeners wait for a restart, as
            // in openloopd.
            daemon.running.audio = settings.audio;
            daemon.running.play_on_mac = settings.play_on_mac;
            daemon.running.telemetry_cache_mb = settings.telemetry_cache_mb;
            daemon.saved = settings;
            let cap_mb = daemon.running.telemetry_cache_mb;
            daemon
                .telemetry
                .advance(now_ms(), telemetry_scene(scene), cap_mb);
            Response::Applied {
                restart_needed: daemon.saved != daemon.running,
            }
        }
        Request::Restart => {
            daemon.running = daemon.saved.clone();
            daemon.started_ms = now_ms() + RESTART_GAP.as_millis() as u64;
            daemon.pid += 1;
            daemon.down_until = Some(Instant::now() + RESTART_GAP);
            Response::Done {
                message: "openloopd is restarting".into(),
            }
        }
        Request::Log { lines } => Response::Log {
            lines: log(scene, daemon, lines as usize),
        },
        Request::AudioPermission => {
            thread::sleep(Duration::from_millis(600));
            daemon.permission = Permission::Granted;
            daemon
                .notes
                .push("System Audio Recording permission granted".into());
            Response::Done {
                message: "System Audio Recording is allowed".into(),
            }
        }
        Request::AudioCheck => {
            thread::sleep(Duration::from_secs(2));
            if daemon.permission == Permission::Granted {
                daemon
                    .notes
                    .push("audio check: 440 Hz at -12.1 dBFS over 3.0 s".into());
                Response::Done {
                    message: "Captured the 440 Hz test tone at -12.1 dBFS over 3.0 s".into(),
                }
            } else {
                Response::Error {
                    message: "the tap is not allowed yet: ask for the permission first".into(),
                }
            }
        }
        Request::RegisterApp { app } => register(daemon, app),
        Request::RemoveApp { id } => match daemon.apps.iter().position(|e| e.app.id == id) {
            Some(i) => {
                let entry = daemon.apps.remove(i);
                done(format!("removed {}", entry.app.name))
            }
            None => unknown(&id),
        },
        Request::LaunchApp { id } => {
            thread::sleep(Duration::from_millis(400));
            let pid = daemon.next_pid;
            match daemon.apps.iter_mut().find(|e| e.app.id == id) {
                Some(entry) if entry.running => {
                    error(format!("{} is already running", entry.app.name))
                }
                Some(entry) => {
                    daemon.next_pid += 7;
                    *entry = AppEntry {
                        running: true,
                        pid: Some(pid),
                        started_ms: Some(now_ms()),
                        last_error: None,
                        ..entry.clone()
                    };
                    done(format!("started {} (pid {pid})", entry.app.name))
                }
                None => unknown(&id),
            }
        }
        Request::StopApp { id } => match daemon.apps.iter_mut().find(|e| e.app.id == id) {
            Some(entry) if entry.running => {
                *entry = stopped(entry.app.clone(), None);
                done(format!("stopped {}", entry.app.name))
            }
            Some(entry) => error(format!("{} is not running", entry.app.name)),
            None => unknown(&id),
        },
        Request::StopSession { session } => {
            if status(scene, daemon)
                .sessions
                .iter()
                .any(|s| s.id == session)
            {
                done(format!("asked session {session}'s app to quit"))
            } else {
                error(format!("Session {session} has ended."))
            }
        }
        Request::AppIcon { id } => match daemon.apps.iter().position(|e| e.app.id == id) {
            Some(_) => Response::Icon {
                size: ICON_SIZE,
                rgba: icon(&id),
            },
            None => unknown(&id),
        },
        // The scripted "Hello" session runs a Godot project the library does not have yet.
        Request::DraftApp { session: 2 } => {
            let taken: Vec<&str> = daemon.apps.iter().map(|e| e.app.id.as_str()).collect();
            let id = if taken.contains(&"hello") {
                "hello-2"
            } else {
                "hello"
            };
            Response::Draft {
                app: RegisteredApp {
                    id: id.into(),
                    name: "Hello".into(),
                    launch: Launch::Bundle {
                        path: "/Applications/Godot.app".into(),
                        args: vec!["--path".into(), "/Users/me/Projects/hello".into()],
                    },
                    icon: None,
                    openloop_runtime: true,
                },
            }
        }
        Request::DraftApp { session } => Response::Error {
            message: format!("Session {session} has ended."),
        },
        Request::WifiStatus => Response::Wifi {
            status: ctl::WifiStatus {
                on: daemon.running.wifi,
                port: daemon.running.wifi_port,
                ..ctl::WifiStatus::default()
            },
            message: String::new(),
        },
        // The app does not pair headsets, so the mock keeps no pairings to change; saying it
        // did would hide a caller that starts relying on these.
        Request::WifiPair { .. } | Request::WifiForget { .. } => {
            error("The mock openloopd pairs no headsets over Wi-Fi.".into())
        }
        Request::TelemetryCatalog => daemon.telemetry.catalog(),
        Request::Telemetry {
            since,
            series,
            max_points,
        } => daemon.telemetry.query(since, series.as_deref(), max_points),
        Request::TelemetryUsage => daemon.telemetry.usage(daemon.running.telemetry_cache_mb),
        Request::TelemetryExport {
            from_ms,
            to_ms,
            format,
            path,
            series,
        } => {
            // Long enough for the app's busy state to show.
            thread::sleep(Duration::from_millis(500));
            daemon
                .telemetry
                .export((from_ms, to_ms), format, &path, series.as_deref())
        }
        Request::TelemetryClear => daemon.telemetry.clear(),
        Request::TelemetryDump {
            from_ms,
            to_ms,
            path,
        } => {
            thread::sleep(Duration::from_millis(800));
            let status = status(scene, daemon);
            let log = log(scene, daemon, 5000);
            daemon
                .telemetry
                .dump((from_ms, to_ms), &path, now_ms(), &status, &log)
        }
    };
    ctl::write_line(&mut writer, &response)
}

fn telemetry_scene(scene: Scene) -> telemetry::Scene {
    telemetry::Scene {
        linked: matches!(scene, Scene::LinkedAdb | Scene::LinkedUsb),
        route: if scene == Scene::LinkedAdb { 1 } else { 2 },
        sessions: if scene == Scene::LinkedUsb { 2 } else { 0 },
    }
}

fn quest(serial: &str) -> Headset {
    Headset {
        serial: Some(serial.into()),
        adb_state: Some("device".into()),
        model: Some("Quest 3".into()),
        ..Headset::default()
    }
}

fn profile() -> Profile {
    Profile {
        name: "Meta Quest 3".into(),
        eye_size: [2064, 2208],
        refresh_rate: 90.0,
        refresh_rates: vec![72.0, 80.0, 90.0, 120.0],
        interaction_profile: "/interaction_profiles/oculus/touch_controller".into(),
        supports_hevc: true,
        audio_sample_rate: 48_000,
        audio_channels: 2,
    }
}

fn status(scene: Scene, daemon: &Daemon) -> Status {
    let serial = "2G0YC5ZG0000QA";
    let linked_since = now_ms() - 4 * 60 * 1000 - 21 * 1000;
    let (headsets, link, sessions) = match scene {
        Scene::NoDaemon | Scene::NoHeadset => (Vec::new(), None, Vec::new()),
        Scene::Unauthorized => (
            vec![Headset {
                adb_state: Some("unauthorized".into()),
                ..quest(serial)
            }],
            None,
            Vec::new(),
        ),
        Scene::LinkedAdb => (
            vec![Headset {
                tunnelled: true,
                linked: true,
                ..quest(serial)
            }],
            Some(Link {
                route: Route::Adb,
                since_ms: linked_since,
                greeted: true,
                tracking: true,
                synced: true,
                profile: Some(profile()),
                video_size: None,
            }),
            Vec::new(),
        ),
        Scene::LinkedUsb => (
            vec![Headset {
                tunnelled: true,
                usb_network_interface: Some("en9".into()),
                linked: true,
                ..quest(serial)
            }],
            Some(Link {
                route: Route::UsbNetwork,
                since_ms: linked_since,
                greeted: true,
                tracking: true,
                synced: true,
                profile: Some(profile()),
                video_size: Some([2352, 2464]),
            }),
            vec![
                AppSession {
                    id: 3,
                    app: "hello_xr".into(),
                    engine: "hello_xr".into(),
                    pid: Some(51_204),
                    foreground: true,
                    phase: "focused".into(),
                    app_id: Some("hello-xr".into()),
                },
                AppSession {
                    id: 2,
                    app: "Hello".into(),
                    engine: "Godot Engine".into(),
                    pid: Some(50_877),
                    foreground: false,
                    phase: "idle".into(),
                    app_id: None,
                },
            ],
        ),
    };
    let mut notes = daemon.notes.clone();
    if scene == Scene::LinkedUsb {
        notes.push("capturing hello_xr (pid 51204): 48000 Hz, 2 channels".into());
    }
    Status {
        protocol: ctl::PROTOCOL,
        version: "0.1.0 (mock)".into(),
        pid: daemon.pid,
        started_ms: daemon.started_ms,
        running: daemon.running.clone(),
        saved: daemon.saved.clone(),
        headsets,
        link,
        sessions,
        audio: Audio {
            source: daemon.running.audio,
            play_on_mac: daemon.running.play_on_mac && daemon.running.audio == AudioSource::Tap,
            permission: daemon.permission.clone(),
            notes,
        },
        adb_available: true,
        apps: apps(scene, daemon),
    }
}

/// The library as the scene shows it: the newest app started is in front while a headset is
/// linked.
fn apps(scene: Scene, daemon: &Daemon) -> Vec<AppEntry> {
    let linked = matches!(scene, Scene::LinkedAdb | Scene::LinkedUsb);
    let front = daemon
        .apps
        .iter()
        .filter(|e| e.running)
        .max_by_key(|e| e.started_ms)
        .map(|e| e.app.id.clone());
    daemon
        .apps
        .iter()
        .map(|e| AppEntry {
            in_front: linked && front.as_deref() == Some(e.app.id.as_str()),
            ..e.clone()
        })
        .collect()
}

fn library() -> Vec<AppEntry> {
    let kenbu = RegisteredApp {
        id: "kenbu".into(),
        name: "Kenbu".into(),
        launch: Launch::Bundle {
            path: "/Applications/Kenbu.app".into(),
            args: Vec::new(),
        },
        icon: None,
        openloop_runtime: true,
    };
    let hello = RegisteredApp {
        id: "hello-xr".into(),
        name: "hello_xr".into(),
        launch: Launch::Command {
            program: "/opt/openloop/build/hello_xr/hello_xr".into(),
            args: vec!["-g".into(), "Metal".into(), "-v".into()],
            cwd: None,
            env: vec![("XR_LOADER_DEBUG".into(), "error".into())],
        },
        icon: None,
        openloop_runtime: true,
    };
    vec![
        AppEntry {
            running: true,
            pid: Some(51_877),
            started_ms: Some(now_ms() - 2 * 60 * 1000 - 40 * 1000),
            ..stopped(kenbu, None)
        },
        stopped(
            hello,
            Some(
                "exited with status 1: xrCreateInstance failed with XR_ERROR_RUNTIME_UNAVAILABLE"
                    .into(),
            ),
        ),
    ]
}

fn stopped(app: RegisteredApp, last_error: Option<String>) -> AppEntry {
    AppEntry {
        app,
        running: false,
        pid: None,
        started_ms: None,
        in_front: false,
        last_error,
    }
}

fn register(daemon: &mut Daemon, app: RegisteredApp) -> Response {
    if !ctl::valid_app_id(&app.id) {
        return error(format!("{:?} cannot name an app", app.id));
    }
    if app.name.trim().is_empty() {
        return error("an app needs a name".into());
    }
    match daemon.apps.iter_mut().find(|e| e.app.id == app.id) {
        Some(entry) => {
            let message = format!("updated {}", app.name);
            entry.app = app;
            done(message)
        }
        None => {
            let message = format!("registered {}", app.name);
            daemon.apps.push(stopped(app, None));
            done(message)
        }
    }
}

fn done(message: String) -> Response {
    Response::Done { message }
}

fn error(message: String) -> Response {
    Response::Error { message }
}

fn unknown(id: &str) -> Response {
    error(format!("no app {id:?} is registered"))
}

/// A diagonal gradient in two colours picked from `id`, with a light ring in the middle.
fn icon(id: &str) -> Vec<u8> {
    let hash = id.bytes().fold(2_166_136_261u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16_777_619)
    });
    let hue = (hash % 360) as f32;
    let from = rgb(hue, 0.70, 0.58);
    let to = rgb((hue + 40.0) % 360.0, 0.75, 0.38);
    let n = f32::from(ICON_SIZE);
    let mut rgba = Vec::with_capacity(usize::from(ICON_SIZE).pow(2) * 4);
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let (fx, fy) = (f32::from(x) + 0.5, f32::from(y) + 0.5);
            let t = (fx + fy) / (2.0 * n);
            let mut pixel = [0.0f32; 3];
            for c in 0..3 {
                pixel[c] = from[c] + (to[c] - from[c]) * t;
            }
            let r = ((fx - n / 2.0).powi(2) + (fy - n / 2.0).powi(2)).sqrt() / n;
            let ring = (1.0 - ((r - 0.24).abs() - 0.045) * n).clamp(0.0, 1.0) * 0.9;
            for value in &mut pixel {
                *value += (1.0 - *value) * ring;
            }
            rgba.extend(pixel.map(|v| (v * 255.0).round() as u8));
            rgba.push(255);
        }
    }
    rgba
}

/// HSL to RGB, each 0 to 1.
fn rgb(hue: f32, saturation: f32, lightness: f32) -> [f32; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let h = hue / 60.0;
    let x = chroma * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    [r + m, g + m, b + m]
}

fn log(scene: Scene, daemon: &Daemon, lines: usize) -> Vec<String> {
    let mut log = vec![
        format!("openloopd 0.1.0 (mock) starting, pid {}", daemon.pid),
        "control: listening".into(),
        "adb: server answers".into(),
        "listening on 127.0.0.1:47800 for adb".into(),
    ];
    match scene {
        Scene::NoDaemon | Scene::NoHeadset => log.push("adb: no devices".into()),
        Scene::Unauthorized => {
            log.push("adb: 2G0YC5ZG0000QA is unauthorized: accept the prompt in the headset".into())
        }
        Scene::LinkedAdb | Scene::LinkedUsb => {
            log.push("adb reverse tcp:47800 on 2G0YC5ZG0000QA".into());
            log.push("headset connected over adb".into());
            log.push("hello from Meta Quest 3: 2064x2208 per eye at 90 Hz, HEVC".into());
            log.push("clock sync: offset settled, best round trip 0.41 ms".into());
        }
    }
    if scene == Scene::LinkedUsb {
        log.push("USB network up on en9, listening on [fe80::1%en9]:47800".into());
        log.push("headset connected over USB networking".into());
        log.push("session 2 (Godot Engine, Hello) began".into());
        log.push("session 3 (hello_xr) began, now in front".into());
        log.push("video: 2352x2464 per eye, HEVC, 90 Hz".into());
    }
    let skip = log.len().saturating_sub(lines);
    let base = now_ms() / 1000;
    log.into_iter()
        .skip(skip)
        .enumerate()
        .map(|(i, line)| format!("{} {line}", clock(base - 60 + i as u64 * 3)))
        .collect()
}

/// UTC hh:mm:ss, which is all a mock log needs.
fn clock(secs: u64) -> String {
    let s = secs % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}
