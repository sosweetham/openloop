//! Telemetry on a test instance of `openloopd` (docs/ARCHITECTURE.md § Telemetry): a fake headset
//! streams tracking and its `ClientStats`, and the control API polls the live window, reports
//! the cache's usage, exports it, dumps it for a bug report, caps it and clears it. The instance
//! has its own socket, settings, app library and cache, on a free loopback port, and leaves adb,
//! USB networking and Core Audio alone.

#![cfg(target_os = "macos")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use openloop_control::{
    ExportFormat, Request, Response, Settings, TelemetryData, TelemetryUsage, TrackData, call_at,
};
use openloop_fake_headset::{Config, FakeHeadset};

struct Instance {
    child: Child,
    dir: PathBuf,
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn start(dir: &Path) -> Instance {
    let log = fs::File::create(dir.join("openloopd.log")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_openloopd"))
        .args([
            "--service",
            &format!("dev.openloop.test.telemetry.{}", std::process::id()),
            "--usb-port",
            "0",
            "--no-adb",
            "--no-ncm",
            "--audio",
            "synthetic",
        ])
        .arg("--reports")
        .arg(dir.join("sessions"))
        .arg("--audio-state")
        .arg(dir.join("audio-state"))
        .arg("--app-logs")
        .arg(dir.join("app-logs"))
        .env("OPENLOOP_CONTROL_SOCKET", dir.join("control.sock"))
        .env("OPENLOOP_SETTINGS", dir.join("settings.json"))
        .env("OPENLOOP_APPS", dir.join("apps.json"))
        .env("OPENLOOP_TELEMETRY", dir.join("telemetry"))
        .env_remove("OPENLOOP_USB_PORT")
        .env_remove("OPENLOOP_AUDIO")
        .env_remove("OPENLOOP_NCM")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .unwrap();
    Instance {
        child,
        dir: dir.to_owned(),
    }
}

fn headset_port(dir: &Path) -> u16 {
    let mut port = None;
    wait_until("the headset listener never came up", || {
        let log = fs::read_to_string(dir.join("openloopd.log")).unwrap_or_default();
        port = log
            .lines()
            .find_map(|line| line.split("headset listener on 127.0.0.1:").nth(1))
            .and_then(|rest| rest.trim().parse().ok());
        port.is_some()
    });
    port.unwrap()
}

fn poll(socket: &Path, since: Option<u64>, series: &[&str]) -> TelemetryData {
    let request = Request::Telemetry {
        since,
        series: Some(series.iter().map(|s| (*s).to_owned()).collect()),
        max_points: 10_000,
    };
    match call_at(socket, &request).unwrap() {
        Response::Telemetry(data) => *data,
        other => panic!("{other:?}"),
    }
}

fn usage(socket: &Path) -> TelemetryUsage {
    match call_at(socket, &Request::TelemetryUsage).unwrap() {
        Response::TelemetryUsage(usage) => usage,
        other => panic!("{other:?}"),
    }
}

fn track<'a>(data: &'a TelemetryData, id: &str) -> &'a TrackData {
    data.tracks
        .iter()
        .find(|t| t.track == id)
        .unwrap_or_else(|| panic!("no {id} track in {data:?}"))
}

/// The values of series `id` that are not missing.
fn values(data: &TelemetryData, id: &str) -> Vec<f32> {
    data.tracks
        .iter()
        .flat_map(|t| &t.series)
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
        .values
        .iter()
        .flatten()
        .copied()
        .collect()
}

fn written(response: Response) -> (PathBuf, u64) {
    match response {
        Response::Written { path, bytes } => (path, bytes),
        other => panic!("{other:?}"),
    }
}

#[test]
fn telemetry_is_polled_exported_dumped_capped_and_cleared() {
    let dir = std::env::temp_dir().join(format!("openloopd-telemetry-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // The canonical form: the cache's path comes back as openloopd was given it.
    let dir = fs::canonicalize(&dir).unwrap();
    let cache = dir.join("telemetry");
    openloop_control::save_settings_to(
        &dir.join("settings.json"),
        &Settings {
            telemetry_cache_mb: 5,
            ..Settings::default()
        },
    )
    .unwrap();
    let _instance = start(&dir);
    let socket = dir.join("control.sock");
    wait_until("the control socket never appeared", || socket.exists());

    let Response::TelemetryCatalog { tracks, series } =
        call_at(&socket, &Request::TelemetryCatalog).unwrap()
    else {
        panic!("no catalog");
    };
    let ids: Vec<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["scalars", "poses", "headset"]);
    for id in [
        "link.rtt_ms",
        "video.sent_fps",
        "head.yaw",
        "right.trigger",
        "headset.decoded_fps",
    ] {
        assert!(series.iter().any(|s| s.id == id), "{id} is in the catalog");
    }

    let headset = FakeHeadset::connect(Config::new(headset_port(&dir))).unwrap();
    let wanted = [
        "link.up",
        "link.rtt_ms",
        "link.rx_bps",
        "tracking.rate_hz",
        "head.y",
        "head.yaw",
        "headset.render_fps",
        "headset.battery_percent",
    ];
    let mut data = TelemetryData::default();
    wait_until("no rates, poses and headset reports came through", || {
        data = poll(&socket, None, &wanted);
        values(&data, "headset.battery_percent").len() >= 2
            && values(&data, "tracking.rate_hz")
                .last()
                .is_some_and(|&r| r > 60.0)
    });
    assert!(!data.gap);
    assert_eq!(values(&data, "link.up").last(), Some(&1.0));
    assert!(
        values(&data, "link.rtt_ms")
            .iter()
            .all(|&ms| (0.0..100.0).contains(&ms))
    );
    assert!(
        values(&data, "link.rx_bps")
            .last()
            .is_some_and(|&b| b > 1000.0),
        "tracking flows in"
    );
    let heights = values(&data, "head.y");
    assert!(
        !heights.is_empty() && heights.iter().all(|y| (1.0..2.5).contains(y)),
        "{heights:?}"
    );
    assert_eq!(values(&data, "headset.battery_percent").last(), Some(&80.0));
    let render = values(&data, "headset.render_fps");
    assert!(
        render
            .last()
            .is_some_and(|&fps| (60.0..120.0).contains(&fps)),
        "{render:?}"
    );
    let poses = track(&data, "poses");
    assert!(poses.t_ms.windows(2).all(|w| w[0] <= w[1]));

    // Polling from the last row gets only what came after it.
    let last_t = *track(&data, "scalars").t_ms.last().unwrap();
    thread::sleep(Duration::from_millis(400));
    let next = poll(&socket, Some(data.seq), &wanted);
    assert!(next.seq > data.seq);
    assert!(!next.gap);
    let new_scalars = &track(&next, "scalars").t_ms;
    assert!(
        (2..=8).contains(&new_scalars.len()) && new_scalars.iter().all(|&t| t > last_t),
        "{new_scalars:?} after {last_t}"
    );

    let out = dir.join("export.csv");
    let (path, bytes) = written(
        call_at(
            &socket,
            &Request::TelemetryExport {
                from_ms: None,
                to_ms: None,
                format: ExportFormat::Csv,
                path: out.clone(),
                series: None,
            },
        )
        .unwrap(),
    );
    assert_eq!(path, out);
    assert!(bytes > 1000);
    let csv = fs::read_to_string(&out).unwrap();
    let header = csv.lines().next().unwrap();
    assert!(header.starts_with("t_ms,track,link.up,"), "{header}");
    assert!(
        csv.lines().any(|l| l.contains(",headset,")),
        "a headset row"
    );
    let json_out = dir.join("export.json");
    written(
        call_at(
            &socket,
            &Request::TelemetryExport {
                from_ms: Some(last_t),
                to_ms: None,
                format: ExportFormat::Json,
                path: json_out.clone(),
                series: Some(vec!["head.yaw".into()]),
            },
        )
        .unwrap(),
    );
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(&json_out).unwrap()).unwrap();
    assert_eq!(doc["tracks"][0]["columns"][0], "head.yaw");
    let rows = doc["rows"].as_array().unwrap();
    assert!(!rows.is_empty() && rows.iter().all(|r| r[1].as_u64().unwrap() >= last_t));

    let disk = usage(&socket);
    assert_eq!(disk.dir, cache);
    assert_eq!(disk.cap_mb, 5);
    assert!(disk.chunks >= 1 && disk.bytes > 0, "{disk:?}");
    assert!(disk.oldest_ms.is_some() && disk.newest_ms >= disk.oldest_ms);

    for refused in [
        Request::TelemetryExport {
            from_ms: None,
            to_ms: None,
            format: ExportFormat::Csv,
            path: "relative.csv".into(),
            series: None,
        },
        Request::TelemetryExport {
            from_ms: None,
            to_ms: None,
            format: ExportFormat::Json,
            path: dir.join("wrong.csv"),
            series: None,
        },
        Request::TelemetryDump {
            from_ms: None,
            to_ms: None,
            path: dir.join("no-such-folder/dump.tar.gz"),
        },
    ] {
        let answer = call_at(&socket, &refused).unwrap();
        assert!(matches!(answer, Response::Error { .. }), "{answer:?}");
    }

    let dump = dir.join("bug.tar.gz");
    let (_, bytes) = written(
        call_at(
            &socket,
            &Request::TelemetryDump {
                from_ms: None,
                to_ms: None,
                path: dump.clone(),
            },
        )
        .unwrap(),
    );
    assert!(bytes > 0);
    let listed = Command::new("tar").arg("-tzf").arg(&dump).output().unwrap();
    assert!(listed.status.success(), "{listed:?}");
    let names = String::from_utf8(listed.stdout).unwrap();
    for name in [
        "status.json",
        "settings.json",
        "openloopd.log",
        "telemetry.json",
        "manifest.json",
    ] {
        assert!(
            names.lines().any(|l| l.ends_with(&format!("/{name}"))),
            "{name} in {names}"
        );
    }

    let applied = call_at(
        &socket,
        &Request::Apply {
            settings: Settings {
                telemetry_cache_mb: 0,
                ..Settings::default()
            },
        },
    )
    .unwrap();
    assert_eq!(
        applied,
        Response::Applied {
            restart_needed: false
        },
        "the cap needs no restart"
    );
    let off = usage(&socket);
    assert_eq!(
        (off.chunks, off.bytes, off.cap_mb),
        (0, 0, 0),
        "trimmed at once"
    );
    thread::sleep(Duration::from_millis(5500));
    assert_eq!(
        usage(&socket).chunks,
        0,
        "nothing is written under a cap of 0"
    );

    let cleared_at = now_ms();
    assert!(matches!(
        call_at(&socket, &Request::TelemetryClear).unwrap(),
        Response::Done { .. }
    ));
    let after = usage(&socket);
    assert!(
        after.live_oldest_ms.is_none_or(|t| t >= cleared_at - 50),
        "{after:?}"
    );
    let fresh = poll(&socket, None, &wanted);
    assert!(
        track(&fresh, "scalars")
            .t_ms
            .iter()
            .all(|&t| t >= cleared_at - 50)
    );

    let report = headset.finish();
    assert!(report.passed, "{:?}", report.errors);
    assert!(report.client_stats_sent >= 2);
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}
