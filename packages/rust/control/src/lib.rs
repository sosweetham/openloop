//! The control API between `openloopd` and the OpenLoop desktop app (`apps/openloop-app`): what
//! the app shows (`Status`) and what it may change (`Settings`, `Request`), as one JSON object per
//! line over a local socket. It carries no frame, pose or audio data and never runs on a
//! real-time path; `openloopd` serves it from a thread of its own (docs/ARCHITECTURE.md
//! § Control API).
//!
//! The socket is a Unix domain socket where there is one (`socket_path`); a Windows build will
//! use a named pipe behind the same `Client`. Only the user who runs `openloopd` can open it: the
//! socket's directory is that user's own.

use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Raised on any change a peer of the other version could misread; both sides refuse a
/// difference. 2: Wi-Fi (`Route::Wifi`, `Settings::wifi`, the `Wifi*` requests).
pub const PROTOCOL: u32 = 2;
/// Moves the socket (tests and side-by-side instances).
pub const SOCKET_VAR: &str = "OPENLOOP_CONTROL_SOCKET";
/// Moves the settings file.
pub const SETTINGS_VAR: &str = "OPENLOOP_SETTINGS";
/// Moves the app library's file.
pub const APPS_VAR: &str = "OPENLOOP_APPS";
/// Moves the telemetry cache.
pub const TELEMETRY_VAR: &str = "OPENLOOP_TELEMETRY";
/// Moves the media picture cache.
pub const MEDIA_CACHE_VAR: &str = "OPENLOOP_MEDIA_CACHE";
/// The folders drives are mounted in, `:`-separated, in place of the system's (tests).
pub const MEDIA_MOUNTS_VAR: &str = "OPENLOOP_MEDIA_MOUNTS";
/// Moves the latency file (docs/ARCHITECTURE.md § Time).
pub const LATENCY_VAR: &str = "OPENLOOP_LATENCY";
/// Moves the Wi-Fi key and the headsets paired over Wi-Fi (tests and side-by-side instances).
pub const WIFI_STATE_VAR: &str = "OPENLOOP_WIFI_STATE";
/// The telemetry cache's size cap unless the settings say otherwise.
pub const DEFAULT_TELEMETRY_CACHE_MB: u32 = 200;
/// The largest cap `Apply` takes: 100 GB.
pub const MAX_TELEMETRY_CACHE_MB: u32 = 100_000;
/// The headset's default port, on loopback through adb and on its USB network.
pub const DEFAULT_USB_PORT: u16 = 47800;
/// The UDP port headsets reach `openloopd` on over Wi-Fi unless the settings say otherwise.
pub const DEFAULT_WIFI_PORT: u16 = 47801;
/// How long a call waits for `openloopd`'s answer, but for the requests `Request::timeout`
/// gives longer.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// Where the app's sound goes in the headset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioSource {
    /// The app in front, captured with a Core Audio process tap.
    #[default]
    Tap,
    /// A test tone.
    Synthetic,
    /// None: the sound stays on the Mac.
    Off,
}

/// What `openloopd` runs with. Saved in `settings_path()`; a command-line flag given at launch
/// wins over the file for that run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub audio: AudioSource,
    /// With `Tap`, the app is heard on the Mac as well as in the headset (the tap leaves it
    /// unmuted); otherwise the tap mutes it on the Mac.
    pub play_on_mac: bool,
    /// Keep `adb reverse` up on every attached headset.
    pub adb: bool,
    /// Listen on the headset's USB network (NCM).
    pub usb_network: bool,
    pub usb_port: u16,
    /// Listen for USB networking on this interface instead of the Quest's own; for tests or a
    /// Quest the check misses. Never a shared network: the headset protocol has no
    /// authentication.
    pub ncm_interface: Option<String>,
    /// The most the telemetry cache keeps on disk, in megabytes; the oldest chunks go first.
    /// 0 keeps nothing on disk, only the live window in memory. Applies at once.
    pub telemetry_cache_mb: u32,
    /// Serve the headsets paired with this Mac over Wi-Fi.
    pub wifi: bool,
    /// The UDP port Wi-Fi listens on.
    pub wifi_port: u16,
    /// The GPU that converts movies on Linux: a render node (`/dev/dri/renderD129`) or its
    /// maker (`intel`, `amd`, `nvidia`). `None`, or one that cannot convert, leaves the choice
    /// to openloopd: the first GPU that keeps HDR, else the first that encodes H.264. macOS
    /// converts with VideoToolbox whatever this says.
    pub gpu: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            audio: AudioSource::Tap,
            play_on_mac: false,
            adb: true,
            usb_network: true,
            usb_port: DEFAULT_USB_PORT,
            ncm_interface: None,
            telemetry_cache_mb: DEFAULT_TELEMETRY_CACHE_MB,
            wifi: true,
            wifi_port: DEFAULT_WIFI_PORT,
            gpu: None,
        }
    }
}

/// How a linked headset reaches the Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    Adb,
    UsbNetwork,
    Wifi,
}

/// A headset the Mac can see, linked or not: an adb device, a Quest on USB, or both.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Headset {
    /// adb's serial, when adb sees it.
    pub serial: Option<String>,
    /// adb's state: "device", "unauthorized", "offline", ...
    pub adb_state: Option<String>,
    /// The product as USB or adb names it ("Quest 3").
    pub model: Option<String>,
    /// Whether `adb reverse` is in place on it.
    pub tunnelled: bool,
    /// Its USB network's interface on the Mac ("en9"), while that network is up.
    pub usb_network_interface: Option<String>,
    /// Whether it is the headset the link serves.
    pub linked: bool,
}

/// The headset the link serves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub route: Route,
    /// Unix time in milliseconds when the link came up.
    pub since_ms: u64,
    /// Its hello arrived (and with it `profile`).
    pub greeted: bool,
    /// Tracking arrives.
    pub tracking: bool,
    /// The clocks agree, so video may flow.
    pub synced: bool,
    pub profile: Option<Profile>,
    /// The size the video is encoded at, per eye.
    pub video_size: Option<[u32; 2]>,
}

/// What a headset says about itself in its hello (openloop_protocol::DeviceProfile).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub eye_size: [u32; 2],
    pub refresh_rate: f32,
    pub refresh_rates: Vec<f32>,
    pub interaction_profile: String,
    pub supports_hevc: bool,
    pub audio_sample_rate: u32,
    pub audio_channels: u8,
}

/// An OpenXR app's session with `openloopd`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSession {
    pub id: u64,
    pub app: String,
    pub engine: String,
    pub pid: Option<i32>,
    /// Its video is what the headset shows.
    pub foreground: bool,
    pub phase: String,
    /// The registered app it is a run of, if any: one `openloopd` started, or one whose
    /// executable it runs.
    #[serde(default)]
    pub app_id: Option<String>,
}

/// The System Audio Recording permission the tap needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Permission {
    Granted,
    Blocked {
        reason: String,
    },
    /// Never asked: `Request::AudioPermission` asks.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Audio {
    pub source: AudioSource,
    pub play_on_mac: bool,
    pub permission: Permission,
    /// What the audio path last said (capture started, blocked, ...), newest last.
    pub notes: Vec<String>,
}

/// How a registered app is started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Launch {
    /// A macOS app bundle (`/Applications/Foo.app`), started as Finder starts it, with `args`.
    Bundle {
        path: PathBuf,
        #[serde(default)]
        args: Vec<String>,
    },
    /// A program or script, run directly.
    Command {
        program: PathBuf,
        #[serde(default)]
        args: Vec<String>,
        /// The working directory; the program's own folder when unset.
        #[serde(default)]
        cwd: Option<PathBuf>,
        /// Added to `openloopd`'s environment.
        #[serde(default)]
        env: Vec<(String, String)>,
    },
}

/// An app the headset can start on the Mac (docs/ARCHITECTURE.md § App library). Kept in
/// `apps_path()`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredApp {
    /// Its name in requests: lowercase letters, digits and dashes (`valid_app_id`).
    pub id: String,
    /// What the headset and the desktop app call it.
    pub name: String,
    pub launch: Launch,
    /// An image file for its icon (PNG, JPEG or ICNS); a bundle's own icon when unset.
    #[serde(default)]
    pub icon: Option<PathBuf>,
    /// Start it with OpenLoop as its OpenXR runtime (`XR_RUNTIME_JSON`), whichever runtime the
    /// Mac has active.
    #[serde(default = "yes")]
    pub openloop_runtime: bool,
}

fn yes() -> bool {
    true
}

/// A registered app and what it is doing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppEntry {
    pub app: RegisteredApp,
    /// `openloopd` started it and it has not exited.
    pub running: bool,
    pub pid: Option<u32>,
    /// Unix time in milliseconds when it was started.
    pub started_ms: Option<u64>,
    /// Its session's video is what the headset shows.
    pub in_front: bool,
    /// Why its last start failed or how its last run ended, if not cleanly.
    pub last_error: Option<String>,
}

/// Whether `id` can name a registered app: 1 to 64 of a-z, 0-9 and `-`, not starting with `-`.
pub fn valid_app_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The registered apps: `APPS_VAR`, else `apps.json` beside the settings.
pub fn apps_path() -> PathBuf {
    env::var_os(APPS_VAR)
        .map(PathBuf::from)
        .unwrap_or_else(|| state_dir().join("apps.json"))
}

/// The app library file's contents: `{"apps": [...]}`, in registration order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppsFile {
    #[serde(default)]
    pub apps: Vec<RegisteredApp>,
}

/// Reads the registered apps at `path`; a missing file is none, a broken one an error.
pub fn load_apps_from(path: &Path) -> io::Result<Vec<RegisteredApp>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<AppsFile>(&bytes)
            .map(|file| file.apps)
            .map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Writes `apps` whole to `path`, through a temporary file, as `save_settings_to` does.
pub fn save_apps_to(path: &Path, apps: &[RegisteredApp]) -> io::Result<()> {
    let file = AppsFile {
        apps: apps.to_vec(),
    };
    write_whole(
        path,
        &serde_json::to_vec_pretty(&file).map_err(io::Error::other)?,
    )
}

fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("json.tmp");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(partial, path)
}

/// Everything the app shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub protocol: u32,
    pub version: String,
    pub pid: u32,
    /// Unix time in milliseconds when this `openloopd` started.
    pub started_ms: u64,
    /// What it runs with now.
    pub running: Settings,
    /// What is saved, which differs from `running` until a restart applies it.
    pub saved: Settings,
    pub headsets: Vec<Headset>,
    pub link: Option<Link>,
    pub sessions: Vec<AppSession>,
    pub audio: Audio,
    /// Whether adb's server answers.
    pub adb_available: bool,
    /// The app library, in registration order.
    #[serde(default)]
    pub apps: Vec<AppEntry>,
}

/// Wi-Fi as `openloopd` runs it (docs/ARCHITECTURE.md § Wi-Fi).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WifiStatus {
    /// Whether this `openloopd` serves headsets over Wi-Fi.
    pub on: bool,
    /// This Mac's key, in hex: what headsets know it by.
    pub key: String,
    pub port: u16,
    /// Where headsets on the local network reach it, as `ip:port`.
    pub addresses: Vec<String>,
    pub paired: Vec<WifiHeadset>,
    /// Headsets refused in the last ten minutes, the latest first.
    pub refused: Vec<WifiHeadset>,
    /// Unix time in milliseconds until which the next headset to connect is paired.
    pub pairing_until_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WifiHeadset {
    /// Its key, in hex.
    pub key: String,
    /// What it called itself when it paired; empty for one only refused.
    pub name: String,
    /// Unix time in milliseconds when it paired, or when it was last refused.
    pub at_ms: u64,
}

/// What a telemetry series is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesGroup {
    /// The headset link: traffic, clock sync, the route.
    Link,
    /// Frames from the apps through `openloopd`, and the sessions they come from.
    Video,
    Audio,
    /// Poses, controller input and the tracking stream.
    Tracking,
    /// What the headset itself counts and reports.
    Headset,
}

/// One telemetry series (docs/ARCHITECTURE.md § Telemetry).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeriesInfo {
    /// Stable across versions: `video.sent_fps`, `head.yaw`.
    pub id: String,
    pub name: String,
    /// `fps`, `ms`, `B/s`, `m`, `deg`, `%`, ... or empty for a bare number.
    pub unit: String,
    pub group: SeriesGroup,
    /// The track it is sampled on; series of one track share their timestamps.
    pub track: String,
}

/// Series sampled together, at a fixed rate or as their source reports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub id: String,
    /// 0 for a track sampled whenever its source reports.
    pub rate_hz: f32,
}

/// The answer to `Request::Telemetry`: the rows of each track after `since`, columnar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TelemetryData {
    /// The newest row's sequence number, to pass as the next request's `since`; rows of every
    /// track share one sequence.
    pub seq: u64,
    /// Rows after `since` are missing (they aged out of the live window or `max_points` thinned
    /// them), so the client should replace what it holds rather than append.
    pub gap: bool,
    pub tracks: Vec<TrackData>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackData {
    pub track: String,
    /// Unix time in milliseconds of each row.
    pub t_ms: Vec<u64>,
    pub series: Vec<SeriesValues>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SeriesValues {
    pub id: String,
    /// One per row of its track; `None` where the series had no value (no link, no headset
    /// report).
    pub values: Vec<Option<f32>>,
}

/// The telemetry kept in memory and on disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TelemetryUsage {
    /// Where the chunks live.
    pub dir: PathBuf,
    pub bytes: u64,
    pub chunks: u32,
    /// Unix time in milliseconds of the oldest and newest row on disk.
    pub oldest_ms: Option<u64>,
    pub newest_ms: Option<u64>,
    /// `Settings::telemetry_cache_mb` in effect.
    pub cap_mb: u32,
    /// How far back the live window in memory reaches, in seconds.
    pub live_window_s: u32,
    /// Unix time in milliseconds of the oldest row in memory.
    pub live_oldest_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// One object: the catalog, then each track's rows as arrays (docs/ARCHITECTURE.md
    /// § Telemetry).
    Json,
    /// One header row, `t_ms` and every series; a row fills the columns of its own track.
    Csv,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case")]
pub enum Request {
    Status,
    /// Saves `settings`; what can change at once does, the rest waits for `Restart`.
    Apply {
        settings: Settings,
    },
    /// Relaunches `openloopd`: it answers `Done`, written and flushed, then removes the socket
    /// and exits, and launchd starts it again about a second later. Until then the socket is
    /// gone (connecting fails) and the headset's link is down.
    Restart,
    /// The last `lines` lines of `openloopd`'s log.
    Log {
        lines: u32,
    },
    /// Asks once for the System Audio Recording permission. Answers when the run ends: after a
    /// person has answered the prompt, at most 300 s.
    AudioPermission,
    /// Captures a known tone through the tap and measures it. Answers when the run ends,
    /// usually within 10 s, at most 120 s.
    AudioCheck,
    /// Adds `app` to the library, or replaces the one with its `id`.
    RegisterApp {
        app: RegisteredApp,
    },
    RemoveApp {
        id: String,
    },
    /// Starts app `id`; answers once it has started (or failed to).
    LaunchApp {
        id: String,
    },
    /// Asks app `id` to quit (SIGTERM, then SIGKILL after a grace period).
    StopApp {
        id: String,
    },
    /// App `id`'s icon as the headset gets it.
    AppIcon {
        id: String,
    },
    /// A registration filled in from the running app of `session` (its executable, arguments
    /// and working folder; its bundle when the executable is a bundle's), for a person to check
    /// and pass to `RegisterApp`. Nothing is registered.
    DraftApp {
        session: u64,
    },
    /// Asks the app running `session` to quit, in the library or not: a run `openloopd` started
    /// is stopped as `StopApp` stops it; any other process gets SIGTERM, then SIGKILL if it is
    /// still running after a grace period.
    StopSession {
        session: u64,
    },
    /// Every telemetry series and track this `openloopd` records.
    TelemetryCatalog,
    /// The live window's rows after `since` (all of it when `None`), of the series named (all
    /// when `None`; unknown ids are left out), at most `max_points` rows per track: a longer
    /// run is thinned evenly, keeping the newest. Cheap enough to poll a few times a second.
    Telemetry {
        #[serde(default)]
        since: Option<u64>,
        #[serde(default)]
        series: Option<Vec<String>>,
        #[serde(default = "default_max_points")]
        max_points: u32,
    },
    TelemetryUsage,
    /// Writes the telemetry from `from_ms` to `to_ms` (Unix milliseconds; open-ended when
    /// unset) to `path`, a new or replaceable file whose folder exists, named `.json` or
    /// `.csv` after `format`. The app passes a path the person chose.
    TelemetryExport {
        #[serde(default)]
        from_ms: Option<u64>,
        #[serde(default)]
        to_ms: Option<u64>,
        format: ExportFormat,
        path: PathBuf,
        #[serde(default)]
        series: Option<Vec<String>>,
    },
    /// Deletes the cache on disk and empties the live window.
    TelemetryClear,
    /// A `.tar.gz` at `path` for a bug report: `openloopd`'s log, the apps' logs, the session
    /// reports, the status and settings, and the telemetry from `from_ms` to `to_ms` as JSON.
    TelemetryDump {
        #[serde(default)]
        from_ms: Option<u64>,
        #[serde(default)]
        to_ms: Option<u64>,
        path: PathBuf,
    },
    /// Answered with `Response::Wifi`.
    WifiStatus,
    /// Pairs the headset whose key is `key`, or starts with it for one refused lately. With
    /// none, pairs the one headset refused in the last ten minutes, or else whichever connects
    /// next within two minutes. Answered with `Response::Wifi`.
    WifiPair {
        #[serde(default)]
        key: Option<String>,
    },
    /// Unpairs the headset whose key starts with `key`. Answered with `Response::Wifi`.
    WifiForget {
        key: String,
    },
}

fn default_max_points() -> u32 {
    DEFAULT_MAX_POINTS
}

/// `Request::Telemetry`'s `max_points` when unset; `openloopd` takes at most `MAX_POINTS`.
pub const DEFAULT_MAX_POINTS: u32 = 1_000;
pub const MAX_POINTS: u32 = 20_000;

impl Request {
    /// How long `call` waits for the answer. The audio requests answer when their launchd job
    /// ends: a person may take minutes over the permission prompt, and `openloopd` gives up on
    /// it after 300 s and on the check after 120 s.
    pub fn timeout(&self) -> Duration {
        match self {
            Request::AudioPermission => Duration::from_secs(330),
            Request::AudioCheck => Duration::from_secs(150),
            Request::TelemetryExport { .. } | Request::TelemetryDump { .. } => {
                Duration::from_secs(120)
            }
            _ => CALL_TIMEOUT,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "response", rename_all = "snake_case")]
pub enum Response {
    Status(Box<Status>),
    /// The answer to `DraftApp`.
    Draft {
        app: RegisteredApp,
    },
    /// `size` × `size` pixels of straight-alpha RGBA8, rows top first.
    Icon {
        size: u16,
        rgba: Vec<u8>,
    },
    /// `restart_needed`: some of the saved settings wait for `Request::Restart`.
    Applied {
        restart_needed: bool,
    },
    Log {
        lines: Vec<String>,
    },
    TelemetryCatalog {
        tracks: Vec<TrackInfo>,
        series: Vec<SeriesInfo>,
    },
    Telemetry(Box<TelemetryData>),
    TelemetryUsage(TelemetryUsage),
    /// A file `openloopd` wrote: an export or a dump.
    Written {
        path: PathBuf,
        bytes: u64,
    },
    Done {
        message: String,
    },
    Error {
        message: String,
    },
    /// `message` says what a pairing or unpairing did; for `WifiStatus`, why headsets may not
    /// reach this computer (a firewall, a taken port, loopback only) or that Wi-Fi is off, else
    /// empty.
    Wifi {
        status: WifiStatus,
        message: String,
    },
}

/// The control socket: `SOCKET_VAR`, else `control.sock` beside the settings.
pub fn socket_path() -> PathBuf {
    env::var_os(SOCKET_VAR)
        .map(PathBuf::from)
        .unwrap_or_else(|| state_dir().join("control.sock"))
}

/// The settings file: `SETTINGS_VAR`, else `settings.json` in OpenLoop's state folder.
pub fn settings_path() -> PathBuf {
    env::var_os(SETTINGS_VAR)
        .map(PathBuf::from)
        .unwrap_or_else(|| state_dir().join("settings.json"))
}

/// macOS: ~/Library/Application Support/OpenLoop (where openloopd keeps its audio permission
/// state); elsewhere $XDG_STATE_HOME/openloop, else ~/.local/state/openloop.
pub fn state_dir() -> PathBuf {
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/OpenLoop");
    }
    env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| home.join(".local/state"))
        .join("openloop")
}

/// The Wi-Fi key and the paired headsets: `WIFI_STATE_VAR`, else OpenLoop's state folder.
pub fn wifi_state_dir() -> PathBuf {
    env::var_os(WIFI_STATE_VAR)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(state_dir)
}

/// The telemetry cache: `TELEMETRY_VAR`, else macOS's ~/Library/Caches/OpenLoop/telemetry, else
/// $XDG_CACHE_HOME/openloop/telemetry, else ~/.cache/openloop/telemetry.
pub fn telemetry_dir() -> PathBuf {
    if let Some(dir) = env::var_os(TELEMETRY_VAR).filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos") {
        return home.join("Library/Caches/OpenLoop/telemetry");
    }
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| home.join(".cache"))
        .join("openloop/telemetry")
}

/// Where `openloopd` keeps the pictures it made of the wearer's media: `MEDIA_CACHE_VAR`, else
/// macOS's ~/Library/Caches/OpenLoop/media, else $XDG_CACHE_HOME/openloop/media, else
/// ~/.cache/openloop/media.
pub fn media_cache_dir() -> PathBuf {
    if let Some(dir) = env::var_os(MEDIA_CACHE_VAR).filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos") {
        return home.join("Library/Caches/OpenLoop/media");
    }
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| home.join(".cache"))
        .join("openloop/media")
}

/// The latency file, which `openloopd` keeps while an app streams: `LATENCY_VAR`, else
/// `latency.json` in OpenLoop's state folder.
pub fn latency_path() -> PathBuf {
    env::var_os(LATENCY_VAR)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| state_dir().join("latency.json"))
}

/// Reads the saved settings; a missing file is the defaults, a broken one an error.
pub fn load_settings() -> io::Result<Settings> {
    load_settings_from(&settings_path())
}

/// `load_settings` from the file at `path`.
pub fn load_settings_from(path: &Path) -> io::Result<Settings> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e),
    }
}

/// Writes `settings` whole, through a temporary file, so a reader never sees half of it.
pub fn save_settings(settings: &Settings) -> io::Result<()> {
    save_settings_to(&settings_path(), settings)
}

/// `save_settings` to the file at `path`.
pub fn save_settings_to(path: &Path, settings: &Settings) -> io::Result<()> {
    write_whole(
        path,
        &serde_json::to_vec_pretty(settings).map_err(io::Error::other)?,
    )
}

/// One JSON value and a newline.
pub fn write_line<T: Serialize>(out: &mut impl Write, value: &T) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    out.write_all(&bytes)?;
    out.flush()
}

/// The next line as `T`; `Ok(None)` at the end of the stream.
pub fn read_line<T: for<'de> Deserialize<'de>>(input: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    serde_json::from_str(&line)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// One call to `openloopd`: connects, sends `request`, reads the answer, waiting
/// `request.timeout()` for it.
pub fn call(request: &Request) -> io::Result<Response> {
    call_with_timeout(request, request.timeout())
}

/// `call`, waiting up to `timeout` for the answer.
pub fn call_with_timeout(request: &Request, timeout: Duration) -> io::Result<Response> {
    call_at_with_timeout(&socket_path(), request, timeout)
}

/// `call` on the socket at `socket`.
pub fn call_at(socket: &Path, request: &Request) -> io::Result<Response> {
    call_at_with_timeout(socket, request, request.timeout())
}

/// `call` on the socket at `socket`, waiting up to `timeout` for the answer.
#[cfg(unix)]
pub fn call_at_with_timeout(
    socket: &Path,
    request: &Request,
    timeout: Duration,
) -> io::Result<Response> {
    use std::os::unix::net::UnixStream;
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(CALL_TIMEOUT))?;
    let mut writer = stream.try_clone()?;
    write_line(&mut writer, request)?;
    let mut line = String::new();
    if BufReader::new(stream).read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "openloopd closed the socket",
        ));
    }
    response(&line)
}

/// `line` as a `Response`. A status this build cannot read, from a `openloopd` of another
/// protocol whose `Status` has changed shape, fails as the protocol mismatch it is rather than
/// as the field it trips on.
fn response(line: &str) -> io::Result<Response> {
    serde_json::from_str(line).map_err(|e| {
        let theirs = serde_json::from_str::<serde_json::Value>(line)
            .ok()
            .filter(|value| value["response"] == "status")
            .and_then(|value| value["protocol"].as_u64())
            .filter(|&protocol| protocol != u64::from(PROTOCOL));
        match theirs {
            Some(protocol) => io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "openloopd speaks control protocol {protocol}, this app {PROTOCOL}: update \
                     the one that is older"
                ),
            ),
            None => io::Error::new(io::ErrorKind::InvalidData, e),
        }
    })
}

#[cfg(not(unix))]
pub fn call_at_with_timeout(
    _socket: &Path,
    _request: &Request,
    _timeout: Duration,
) -> io::Result<Response> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the control socket is Unix-only so far",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_of_another_protocol_fails_as_a_mismatch() {
        let line = format!(
            r#"{{"response":"status","protocol":{},"headsets":[{{"route":"carrier_pigeon"}}]}}"#,
            PROTOCOL + 1
        );
        let error = response(&line).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("control protocol"), "{error}");

        // Of this protocol, a status that does not parse is plain bad data.
        let line = format!(r#"{{"response":"status","protocol":{PROTOCOL}}}"#);
        let error = response(&line).unwrap_err();
        assert!(!error.to_string().contains("control protocol"), "{error}");
    }

    #[test]
    fn requests_and_responses_round_trip_as_tagged_json() {
        let request = Request::Apply {
            settings: Settings {
                play_on_mac: true,
                ..Settings::default()
            },
        };
        let text = serde_json::to_string(&request).unwrap();
        assert!(text.starts_with(r#"{"request":"apply""#), "{text}");
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
        let response = Response::Applied {
            restart_needed: true,
        };
        let text = serde_json::to_string(&response).unwrap();
        assert_eq!(text, r#"{"response":"applied","restart_needed":true}"#);
    }

    #[test]
    fn a_settings_file_missing_fields_takes_the_defaults_for_them() {
        let settings: Settings = serde_json::from_str(r#"{"audio":"off"}"#).unwrap();
        assert_eq!(
            settings,
            Settings {
                audio: AudioSource::Off,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_settings_file_from_before_telemetry_keeps_the_default_cap() {
        let settings: Settings = serde_json::from_str(r#"{"usb_port":47801}"#).unwrap();
        assert_eq!(settings.telemetry_cache_mb, DEFAULT_TELEMETRY_CACHE_MB);
    }

    #[test]
    fn telemetry_requests_keep_their_shape() {
        let poll: Request = serde_json::from_str(r#"{"request":"telemetry","since":41}"#).unwrap();
        assert_eq!(
            poll,
            Request::Telemetry {
                since: Some(41),
                series: None,
                max_points: DEFAULT_MAX_POINTS
            }
        );
        let export = Request::TelemetryExport {
            from_ms: Some(1),
            to_ms: None,
            format: ExportFormat::Csv,
            path: "/tmp/t.csv".into(),
            series: None,
        };
        let text = serde_json::to_string(&export).unwrap();
        assert!(
            text.starts_with(r#"{"request":"telemetry_export","from_ms":1"#),
            "{text}"
        );
        assert!(text.contains(r#""format":"csv""#), "{text}");
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), export);
        assert_eq!(export.timeout(), Duration::from_secs(120));
        let data = Response::Telemetry(Box::new(TelemetryData {
            seq: 9,
            gap: false,
            tracks: vec![TrackData {
                track: "scalars".into(),
                t_ms: vec![1000, 1100],
                series: vec![SeriesValues {
                    id: "link.rtt_ms".into(),
                    values: vec![Some(0.5), None],
                }],
            }],
        }));
        assert_eq!(
            serde_json::to_string(&data).unwrap(),
            r#"{"response":"telemetry","seq":9,"gap":false,"tracks":[{"track":"scalars","t_ms":[1000,1100],"series":[{"id":"link.rtt_ms","values":[0.5,null]}]}]}"#
        );
        let info = SeriesInfo {
            id: "head.yaw".into(),
            name: "Head yaw".into(),
            unit: "deg".into(),
            group: SeriesGroup::Tracking,
            track: "poses".into(),
        };
        assert_eq!(
            serde_json::to_string(&info).unwrap(),
            r#"{"id":"head.yaw","name":"Head yaw","unit":"deg","group":"tracking","track":"poses"}"#
        );
    }

    #[test]
    fn app_ids_are_short_lowercase_names() {
        assert!(valid_app_id("kenbu"));
        assert!(valid_app_id("hello-xr-2"));
        for bad in ["", "-x", "Kenbu", "a b", "../x", &"x".repeat(65)] {
            assert!(!valid_app_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_registered_command_round_trips_and_defaults_to_openloops_runtime() {
        let text = r#"{"id":"kenbu","name":"Kenbu","launch":{"kind":"command","program":"/usr/local/bin/godot","args":["--path","/x"]}}"#;
        let app: RegisteredApp = serde_json::from_str(text).unwrap();
        assert!(app.openloop_runtime);
        assert_eq!(app.icon, None);
        let request = Request::RegisterApp { app };
        let again = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&again).unwrap(), request);
    }

    #[test]
    fn the_apps_file_round_trips_and_a_missing_one_is_empty() {
        let dir = std::env::temp_dir().join(format!("olc-apps-{}", std::process::id()));
        let path = dir.join("apps.json");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_apps_from(&path).unwrap(), []);
        let apps = vec![RegisteredApp {
            id: "hello".into(),
            name: "Hello".into(),
            launch: Launch::Bundle {
                path: "/Applications/Hello.app".into(),
                args: vec![],
            },
            icon: None,
            openloop_runtime: false,
        }];
        save_apps_to(&path, &apps).unwrap();
        assert_eq!(load_apps_from(&path).unwrap(), apps);
        std::fs::write(&path, "{").unwrap();
        assert!(load_apps_from(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lines_carry_one_value_each() {
        let mut bytes = Vec::new();
        write_line(&mut bytes, &Request::Status).unwrap();
        write_line(&mut bytes, &Request::Log { lines: 5 }).unwrap();
        let mut input = BufReader::new(&bytes[..]);
        assert_eq!(
            read_line::<Request>(&mut input).unwrap(),
            Some(Request::Status)
        );
        assert_eq!(
            read_line::<Request>(&mut input).unwrap(),
            Some(Request::Log { lines: 5 })
        );
        assert_eq!(read_line::<Request>(&mut input).unwrap(), None);
    }
}
