//! The mock's telemetry: synthetic rows in openloopd's own live window, catalog, export and
//! dump code (apps/openloopd/src/telemetry), so the app sees the real contract: the same ids,
//! sequence numbers, `gap`, thinning, CSV and JSON. The numbers are made up but shaped like a
//! headset streaming at 90 Hz over USB, with occasional spikes and a short link drop every few
//! minutes.

#![allow(dead_code)]

#[path = "../../../../openloopd/src/telemetry/catalog.rs"]
mod catalog;
#[path = "../../../../openloopd/src/telemetry/dump.rs"]
mod dump;
#[path = "../../../../openloopd/src/telemetry/export.rs"]
mod export;
#[path = "../../../../openloopd/src/telemetry/live.rs"]
mod live;

use std::f64::consts::TAU;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};

use catalog::{POSE_HZ, SCALAR_HZ, Track, scalar};
use live::{Live, WINDOW_MS};
use openloop_control::{ExportFormat, Response, TelemetryUsage};

/// Bytes the cache grows by each second while streaming, as measured with the fake headset.
const DISK_BYTES_PER_S: f64 = 4_600.0;
const HEADSET_PERIOD_MS: u64 = 1_000;
/// Every this many seconds the link drops for `DROP_S`.
const DROP_EVERY_S: f64 = 240.0;
const DROP_S: f64 = 5.0;

/// What the scene in front says about the headset.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Scene {
    pub linked: bool,
    /// 1 over adb, 2 over USB networking.
    pub route: u8,
    pub sessions: u8,
}

pub struct Telemetry {
    live: Live,
    next_scalar_ms: u64,
    next_pose_ms: u64,
    next_headset_ms: u64,
    /// The cache on disk, modelled: what it holds and when it began.
    disk_bytes: f64,
    disk_last_ms: u64,
    disk_oldest_ms: Option<u64>,
    dir: PathBuf,
}

impl Telemetry {
    /// A window already full: the mock "has been running" for longer than it holds.
    pub fn new(now_ms: u64, scene: Scene, dir: PathBuf) -> Telemetry {
        let start = now_ms - WINDOW_MS;
        let mut telemetry = Telemetry {
            live: Live::default(),
            next_scalar_ms: start,
            next_pose_ms: start,
            next_headset_ms: start,
            disk_bytes: 37.4e6,
            disk_last_ms: now_ms,
            disk_oldest_ms: Some(now_ms - (37.4e6 / DISK_BYTES_PER_S * 1000.0) as u64),
            dir,
        };
        telemetry.advance(now_ms, scene, u32::MAX);
        telemetry
    }

    /// Samples every row due up to `now_ms`, in time order across the tracks, as openloopd's
    /// sampler does; then grows and trims the modelled cache to `cap_mb`.
    pub fn advance(&mut self, now_ms: u64, scene: Scene, cap_mb: u32) {
        let scalar_step = 1000 / u64::from(SCALAR_HZ);
        let pose_step = 1000 / u64::from(POSE_HZ);
        loop {
            let next = self
                .next_scalar_ms
                .min(self.next_pose_ms)
                .min(self.next_headset_ms);
            if next > now_ms {
                break;
            }
            let t = next as f64 / 1000.0;
            let linked = scene.linked && !dropped(t);
            if next == self.next_scalar_ms {
                self.live
                    .push(Track::Scalars, next, scalars(t, scene, linked));
                self.next_scalar_ms += scalar_step;
            } else if next == self.next_pose_ms {
                if linked {
                    self.live.push(Track::Poses, next, poses(t));
                }
                self.next_pose_ms += pose_step;
            } else {
                if linked {
                    self.live.push(Track::Headset, next, headset(t, scene));
                }
                // Reports arrive about a second apart, never exactly.
                self.next_headset_ms += HEADSET_PERIOD_MS - 40 + (noise(t, 9) * 80.0) as u64;
            }
        }
        if cap_mb == u32::MAX {
            return;
        }
        let elapsed = now_ms.saturating_sub(self.disk_last_ms);
        // Written every 5 s, as openloopd flushes.
        if elapsed >= 5_000 {
            let rate = if scene.linked {
                DISK_BYTES_PER_S
            } else {
                DISK_BYTES_PER_S / 6.0
            };
            self.disk_bytes += rate * elapsed as f64 / 1000.0;
            self.disk_last_ms = now_ms;
            self.disk_oldest_ms.get_or_insert(now_ms - elapsed);
        }
        let cap = f64::from(cap_mb) * 1e6;
        if self.disk_bytes > cap {
            if let Some(oldest) = &mut self.disk_oldest_ms {
                let cut_s = (self.disk_bytes - cap) / DISK_BYTES_PER_S;
                *oldest += (cut_s * 1000.0) as u64;
            }
            self.disk_bytes = cap;
        }
        if self.disk_bytes < 1.0 {
            self.disk_bytes = 0.0;
            self.disk_oldest_ms = None;
        }
    }

    pub fn catalog(&self) -> Response {
        Response::TelemetryCatalog {
            tracks: catalog::tracks(),
            series: catalog::infos(),
        }
    }

    pub fn query(
        &self,
        since: Option<u64>,
        series: Option<&[String]>,
        max_points: u32,
    ) -> Response {
        let max = max_points.min(openloop_control::MAX_POINTS) as usize;
        Response::Telemetry(Box::new(self.live.query(since, series, max)))
    }

    pub fn usage(&self, cap_mb: u32) -> Response {
        let bytes = self.disk_bytes as u64;
        // A chunk closes at an eighth of the cap, 64 KB to 4 MB.
        let chunk = (u64::from(cap_mb) * 1_000_000 / 8).clamp(64_000, 4_000_000);
        Response::TelemetryUsage(TelemetryUsage {
            dir: self.dir.clone(),
            bytes,
            chunks: bytes.div_ceil(chunk) as u32,
            oldest_ms: self.disk_oldest_ms,
            newest_ms: self.disk_oldest_ms.map(|_| self.disk_last_ms),
            cap_mb,
            live_window_s: (WINDOW_MS / 1000) as u32,
            live_oldest_ms: self.live.oldest_ms(),
        })
    }

    pub fn clear(&mut self) -> Response {
        let before = self.disk_bytes;
        self.live.clear();
        self.disk_bytes = 0.0;
        self.disk_oldest_ms = None;
        Response::Done {
            message: format!("Deleted {:.1} MB of telemetry.", before / 1e6),
        }
    }

    /// Exports the live window's rows in the range: the mock keeps nothing else.
    pub fn export(
        &self,
        range: (Option<u64>, Option<u64>),
        format: ExportFormat,
        path: &Path,
        series: Option<&[String]>,
    ) -> Response {
        let extension = match format {
            ExportFormat::Json => ".json",
            ExportFormat::Csv => ".csv",
        };
        if let Err(message) = check_target(path, &[extension]) {
            return Response::Error { message };
        }
        written(
            path,
            write_whole(path, |file| {
                self.export_into(BufWriter::new(file), format, range, series)
                    .map(drop)
            }),
        )
    }

    pub fn dump(
        &self,
        range: (Option<u64>, Option<u64>),
        path: &Path,
        now_ms: u64,
        status: &openloop_control::Status,
        log: &[String],
    ) -> Response {
        if let Err(message) = check_target(path, &[".tar.gz", ".tgz"]) {
            return Response::Error { message };
        }
        let result = write_whole(path, |file| {
            let mut archive =
                dump::Archive::new(BufWriter::new(file), "openloop-dump-mock", now_ms / 1000);
            let manifest = serde_json::json!({
                "format": "openloop-dump",
                "version": 1,
                "from_ms": range.0,
                "to_ms": range.1,
                "written_ms": now_ms,
                "contents": ["status.json", "settings.json", "openloopd.log", "telemetry.json"],
                "note": "written by mock_openloopd",
            });
            archive.add("manifest.json", &to_json(&manifest)?)?;
            archive.add("status.json", &to_json(status)?)?;
            archive.add("settings.json", &to_json(&status.saved)?)?;
            archive.add("openloopd.log", (log.join("\n") + "\n").as_bytes())?;
            let mut telemetry = Vec::new();
            self.export_into(&mut telemetry, ExportFormat::Json, range, None)?;
            archive.add("telemetry.json", &telemetry)?;
            archive.finish()?.flush()
        });
        written(path, result)
    }

    fn export_into(
        &self,
        out: impl Write,
        format: ExportFormat,
        range: (Option<u64>, Option<u64>),
        series: Option<&[String]>,
    ) -> io::Result<u64> {
        let mut writer = export::Writer::start(
            out,
            format,
            export::Columns::select(series),
            &export::Range {
                from_ms: range.0,
                to_ms: range.1,
                exported_ms: super::now_ms(),
            },
        )?;
        for row in self
            .live
            .rows(range.0.unwrap_or(0), range.1.unwrap_or(u64::MAX))
        {
            writer.row(&row)?;
        }
        Ok(writer.finish()?.0)
    }
}

fn to_json(value: &impl serde::Serialize) -> io::Result<Vec<u8>> {
    serde_json::to_vec_pretty(value).map_err(io::Error::other)
}

fn written(path: &Path, result: io::Result<()>) -> Response {
    match result {
        Ok(()) => Response::Written {
            path: path.to_owned(),
            bytes: fs::metadata(path).map_or(0, |m| m.len()),
        },
        Err(e) => Response::Error {
            message: format!("Cannot write {}: {e}", path.display()),
        },
    }
}

fn write_whole(path: &Path, write: impl FnOnce(File) -> io::Result<()>) -> io::Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let result = File::create(&partial)
        .and_then(write)
        .and_then(|()| fs::rename(&partial, path));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// openloopd's refusals, but for the cache, which the mock does not have.
fn check_target(path: &Path, extensions: &[&str]) -> Result<(), String> {
    let shown = path.display();
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(format!("{shown} is not an absolute path."));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !extensions
        .iter()
        .any(|e| name.len() > e.len() && name.ends_with(e))
    {
        return Err(format!("{shown} must be named *{}.", extensions[0]));
    }
    let parent = path.parent().unwrap_or(Path::new("/"));
    if !parent.is_dir() {
        return Err(format!("The folder {} does not exist.", parent.display()));
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => {
            Err(format!("{shown} exists and is not a file."))
        }
        _ => Ok(()),
    }
}

/// A short link drop every `DROP_EVERY_S`, so the charts have gaps to show.
fn dropped(t: f64) -> bool {
    t.rem_euclid(DROP_EVERY_S) < DROP_S
}

/// Deterministic noise in 0..1 for time `t` and channel `k`.
fn noise(t: f64, k: u32) -> f64 {
    let bits = ((t * 1000.0).round() as u64) ^ (u64::from(k) << 48);
    let mut h = bits.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Noise centred on 0, from -1 to 1.
fn jitter(t: f64, k: u32) -> f64 {
    noise(t, k) * 2.0 - 1.0
}

/// 1 during a burst of `width` seconds that starts every `period` seconds (offset `phase`).
fn burst(t: f64, period: f64, phase: f64, width: f64) -> f64 {
    if (t + phase).rem_euclid(period) < width {
        1.0
    } else {
        0.0
    }
}

fn wave(t: f64, period: f64, phase: f64) -> f64 {
    (TAU * t / period + phase).sin()
}

fn scalars(t: f64, scene: Scene, linked: bool) -> Vec<f32> {
    let mut row = vec![f32::NAN; Track::Scalars.width()];
    let mut set = |column: usize, value: f64| row[column] = value as f32;
    use scalar::*;
    set(LINK_UP, if linked { 1.0 } else { 0.0 });
    set(SESSIONS, f64::from(scene.sessions));
    set(SESSIONS_RUNNING, f64::from(scene.sessions.min(1)));
    set(FOREGROUND, if scene.sessions > 0 { 3.0 } else { 0.0 });
    set(TRACKING_LIVE, if linked { 1.0 } else { 0.0 });
    if !linked {
        set(AUDIO_PACKETS, 0.0);
        set(AUDIO_DROPPED, if scene.sessions > 0 { 100.0 } else { 0.0 });
        set(
            DROPPED_NO_HEADSET,
            if scene.sessions > 0 { 90.0 } else { 0.0 },
        );
        return row;
    }
    let rtt_spike = burst(t, 37.0, 0.0, 0.4) * (3.0 + 4.0 * noise(t, 1));
    set(LINK_ROUTE, f64::from(scene.route));
    set(
        RTT,
        0.55 + 0.12 * jitter(t, 2) + 0.08 * wave(t, 23.0, 0.0) + rtt_spike,
    );
    set(RTT_BEST, 0.41);
    set(
        OFFSET_DRIFT,
        12.0 * wave(t, 300.0, 0.5) + 1.5 * jitter(t, 3),
    );
    let streaming = scene.sessions > 0;
    let bitrate = if streaming {
        62.0 + 9.0 * wave(t, 41.0, 0.0) + 4.0 * wave(t, 7.0, 1.0) + 2.5 * jitter(t, 4)
    } else {
        0.0
    };
    let urgent = 5_800.0 + 600.0 * jitter(t, 5);
    let audio = if streaming {
        196_000.0 + 2_000.0 * jitter(t, 6)
    } else {
        0.0
    };
    let video = bitrate * 1e6 / 8.0;
    set(TX_URGENT, urgent);
    set(TX_AUDIO, audio);
    set(TX_VIDEO, video);
    set(TX_MBPS, (urgent + audio + video) * 8.0 / 1e6);
    set(RX, 24_000.0 + 1_500.0 * jitter(t, 7));
    let stall = burst(t, 53.0, 11.0, 0.3);
    set(QUEUE_MAX, (noise(t, 8) * 1.6).floor() + stall * 3.0);
    set(STALLS, stall * (1.0 + noise(t, 9) * 3.0).floor());
    set(WAIT_MAX, 0.25 + 0.15 * noise(t, 10) + stall * 6.5);
    set(WRITE_MEAN, 0.08 + 0.03 * noise(t, 11));
    set(WRITE_MAX, 0.5 + 0.4 * noise(t, 12) + stall * 7.0);
    set(KEYFRAME_REQUESTS, burst(t, 97.0, 3.0, 1.0));
    set(AUDIO_PACKETS, if streaming { 100.0 } else { 0.0 });
    set(AUDIO_DROPPED, 0.0);
    set(AUDIO_OVERRUN, burst(t, 131.0, 17.0, 0.5) * 480.0);
    set(TRACKING_RATE, 90.0 + 0.6 * jitter(t, 13));
    set(
        TRACKING_AGE,
        5.5 + 3.0 * noise(t, 14) + burst(t, 61.0, 5.0, 0.3) * 14.0,
    );
    set(TRACKING_LEAD, 2.1 + 0.4 * jitter(t, 15));
    if !streaming {
        for column in [SUBMITTED, SENT, KEYFRAMES, BITRATE, DROPPED, LOST_BEFORE] {
            set(column, 0.0);
        }
        return row;
    }
    let dropping = burst(t, 29.0, 7.0, 0.6) * (2.0 + 5.0 * noise(t, 16)).floor();
    let submitted = 90.0 + 0.4 * jitter(t, 17) - burst(t, 71.0, 2.0, 1.2) * 12.0;
    set(SUBMITTED, submitted);
    set(SENT, submitted - dropping);
    set(
        KEYFRAMES,
        burst(t, 97.0, 3.0, 1.0) + burst(t, 10.0, 0.0, 0.1),
    );
    set(BITRATE, bitrate);
    set(DROPPED, dropping);
    set(DROPPED_STALE, dropping);
    set(DROPPED_AWAITING_KEYFRAME, 0.0);
    set(DROPPED_NO_HEADSET, 0.0);
    set(LOST_BEFORE, burst(t, 71.0, 2.0, 1.2) * 12.0);
    let encode = 6.4 + 0.7 * wave(t, 19.0, 0.3) + 0.4 * jitter(t, 18);
    set(START_TO_ENCODED, encode);
    set(
        START_TO_ENCODED_MAX,
        encode + 1.5 + 2.0 * noise(t, 19) + dropping * 3.0,
    );
    set(FRAME_INTERVAL, 1000.0 / submitted.max(1.0));
    set(
        FRAME_INTERVAL_MAX,
        12.2 + 1.4 * noise(t, 20) + dropping * 4.0,
    );
    set(QUEUED, 0.18 + 0.08 * noise(t, 21));
    set(SEND, 0.9 + 0.25 * jitter(t, 22) + stall * 3.0);
    set(SEND_MAX, 2.0 + 0.8 * noise(t, 23) + stall * 8.0);
    set(HEADROOM, 27.5 + 1.5 * jitter(t, 24) - dropping * 2.0);
    row
}

/// A quaternion (x, y, z, w) for yaw about +Y, then pitch about +X, then roll about -Z.
fn quaternion(yaw: f64, pitch: f64, roll: f64) -> [f64; 4] {
    let (sy, cy) = (yaw.to_radians() / 2.0).sin_cos();
    let (sp, cp) = (pitch.to_radians() / 2.0).sin_cos();
    let (sr, cr) = (-roll.to_radians() / 2.0).sin_cos();
    // q = qy * qx * qz
    let (x1, y1, z1, w1) = (cy * sp, sy * cp, -sy * sp, cy * cp);
    [
        x1 * cr + y1 * sr,
        y1 * cr - x1 * sr,
        w1 * sr + z1 * cr,
        w1 * cr - z1 * sr,
    ]
}

fn body(row: &mut Vec<f32>, position: [f64; 3], angles: [f64; 3]) {
    let [yaw, pitch, roll] = angles;
    let q = quaternion(yaw, pitch, roll);
    row.extend(
        [
            position[0],
            position[1],
            position[2],
            q[0],
            q[1],
            q[2],
            q[3],
            yaw,
            pitch,
            roll,
        ]
        .map(|v| v as f32),
    );
}

fn poses(t: f64) -> Vec<f32> {
    let mut row = Vec::with_capacity(Track::Poses.width());
    let head_yaw = 28.0 * wave(t, 17.0, 0.0) + 9.0 * wave(t, 5.3, 1.2);
    let head_pitch = -5.0 + 9.0 * wave(t, 11.0, 0.7);
    let head_roll = 3.5 * wave(t, 7.0, 2.1);
    body(
        &mut row,
        [
            0.04 * wave(t, 13.0, 0.0),
            1.64 + 0.015 * wave(t, 3.1, 0.4),
            0.05 * wave(t, 19.0, 1.0),
        ],
        [head_yaw, head_pitch, head_roll],
    );
    for (side, phase) in [(-1.0, 0.0), (1.0, 2.4)] {
        let swing = wave(t, 4.2, phase);
        let grip = [
            side * 0.22 + 0.1 * wave(t, 6.1, phase),
            1.12 + 0.18 * swing,
            -0.32 + 0.12 * wave(t, 5.0, phase + 1.0),
        ];
        let yaw = head_yaw * 0.6 + side * 12.0 + 25.0 * wave(t, 6.7, phase);
        let pitch = -20.0 + 35.0 * swing;
        let roll = side * 15.0 + 30.0 * wave(t, 3.7, phase + 0.5);
        body(&mut row, grip, [yaw, pitch, roll]);
        body(
            &mut row,
            [grip[0], grip[1] + 0.02, grip[2] - 0.05],
            [yaw, pitch - 40.0, roll],
        );
    }
    for (_, phase) in [(-1.0, 0.0), (1.0, 2.4)] {
        let trigger = (wave(t, 2.6, phase) * 1.6).clamp(0.0, 1.0);
        let squeeze = (wave(t, 9.0, phase + 1.0) * 2.0 - 0.6).clamp(0.0, 1.0);
        let buttons =
            if trigger > 0.95 { 1.0 } else { 0.0 } + if squeeze > 0.9 { 2.0 } else { 0.0 };
        row.extend(
            [
                1.0,
                trigger,
                squeeze,
                0.8 * wave(t, 3.3, phase),
                0.8 * wave(t, 3.3, phase + TAU / 4.0),
                buttons,
                buttons + 4.0,
            ]
            .map(|v| v as f32),
        );
    }
    debug_assert_eq!(row.len(), Track::Poses.width());
    row
}

fn headset(t: f64, scene: Scene) -> Vec<f32> {
    let streaming = scene.sessions > 0;
    let fps = if streaming {
        89.6 + 0.4 * jitter(t, 30)
    } else {
        0.0
    };
    let missed = burst(t, 47.0, 4.0, 1.0) * (1.0 + 3.0 * noise(t, 31)).floor();
    let late = if streaming {
        burst(t, 29.0, 7.0, 1.0) * 2.0 + (noise(t, 32) * 1.3).floor()
    } else {
        0.0
    };
    let (decode, lateness) = if streaming {
        (
            4.6 + 0.5 * jitter(t, 33),
            1.1 + 0.6 * noise(t, 34) + late * 0.8,
        )
    } else {
        (f64::NAN, f64::NAN)
    };
    let battery = 82.0 - (t / 190.0).rem_euclid(60.0).floor();
    let underrun = burst(t, 113.0, 9.0, 1.0);
    let row = [
        fps,
        fps,
        fps - (noise(t, 35) * 1.4).floor().min(fps),
        0.0,
        (noise(t, 36) * 1.3).floor().min(fps),
        late,
        decode,
        decode + 2.0 + 1.5 * noise(t, 37),
        lateness,
        lateness + 2.5 + 3.0 * noise(t, 38),
        if streaming {
            1.0 + (noise(t, 39) * 1.5).floor()
        } else {
            0.0
        },
        if streaming {
            64.0 + 8.0 * wave(t, 41.0, 0.0)
        } else {
            0.1
        },
        90.0 - missed,
        1000.0 / 90.0,
        1000.0 / (90.0 - missed),
        11.3 + missed * 8.0 + 0.6 * noise(t, 40),
        missed,
        if streaming { 100.0 } else { 0.0 },
        if streaming {
            (noise(t, 41) * 1.15).floor()
        } else {
            0.0
        },
        0.0,
        underrun,
        underrun * 2.0,
        if streaming {
            42.0 + 6.0 * wave(t, 27.0, 0.3) - underrun * 30.0
        } else {
            0.0
        },
        battery,
        0.0,
        if battery < 70.0 { 1.0 } else { 0.0 },
        f64::from(scene.route),
    ];
    debug_assert_eq!(row.len(), Track::Headset.width());
    row.iter().map(|&v| v as f32).collect()
}
