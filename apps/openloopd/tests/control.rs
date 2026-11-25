//! A test instance of `openloopd`, run as a plain process with its own control socket, settings
//! and app library, answering every control request (docs/ARCHITECTURE.md § Control API,
//! § App library). It binds a free loopback port and leaves adb, USB networking and Core Audio
//! alone; a fake headset stands in for the Quest.

#![cfg(target_os = "macos")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use openloop_control::{
    AppEntry, AudioSource, Launch, RegisteredApp, Request, Response, Settings, Status, call_at,
};
use openloop_fake_headset::{Action, Config, FakeHeadset};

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
        thread::sleep(Duration::from_millis(20));
    }
}

fn start(dir: &Path) -> Instance {
    let log = fs::File::create(dir.join("openloopd.log")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_openloopd"))
        .args([
            "--service",
            &format!("dev.openloop.test.control.{}", std::process::id()),
        ])
        .args([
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
        .env("OPENLOOP_RUNTIME_JSON", dir.join("runtime.json"))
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

#[test]
fn a_test_instance_answers_every_request() {
    let dir = std::env::temp_dir().join(format!("openloopd-control-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let saved = Settings {
        play_on_mac: true,
        ..Settings::default()
    };
    openloop_control::save_settings_to(&dir.join("settings.json"), &saved).unwrap();
    let mut instance = start(&dir);
    let socket = dir.join("control.sock");
    wait_until("the control socket never appeared", || socket.exists());

    let Response::Status(status) = call_at(&socket, &Request::Status).unwrap() else {
        panic!("no status");
    };
    assert_eq!(status.pid, instance.child.id());
    assert_eq!(status.saved, saved);
    assert_eq!(
        status.running.audio,
        AudioSource::Synthetic,
        "the flag wins over the file"
    );
    assert!(
        status.running.play_on_mac,
        "the file sets what no flag does"
    );
    assert!(!status.running.adb && !status.running.usb_network);
    assert!(
        status.headsets.is_empty(),
        "a test instance looks at no hardware"
    );
    assert!(status.link.is_none() && status.sessions.is_empty());
    assert!(!status.adb_available);

    let applied = call_at(
        &socket,
        &Request::Apply {
            settings: Settings::default(),
        },
    )
    .unwrap();
    assert_eq!(
        applied,
        Response::Applied {
            restart_needed: true
        }
    );
    let Response::Status(status) = call_at(&socket, &Request::Status).unwrap() else {
        panic!("no status");
    };
    assert_eq!(status.saved, Settings::default());
    assert!(status.running.play_on_mac, "it applies at the next start");

    let Response::Log { lines } = call_at(&socket, &Request::Log { lines: 50 }).unwrap() else {
        panic!("no log");
    };
    assert!(
        lines.iter().any(|line| line.contains("control API on")),
        "{lines:?}"
    );
    for request in [Request::AudioPermission, Request::AudioCheck] {
        let response = call_at(&socket, &request).unwrap();
        assert!(
            matches!(&response, Response::Error { message } if message.contains("scripts/openloopd.sh")),
            "{response:?}"
        );
    }

    assert!(matches!(
        call_at(&socket, &Request::Restart).unwrap(),
        Response::Done { .. }
    ));
    let mut exited = None;
    wait_until("openloopd did not exit for its restart", || {
        exited = instance.child.try_wait().unwrap();
        exited.is_some()
    });
    assert!(exited.unwrap().success());
    assert!(!socket.exists(), "the socket goes with the process");
}

fn status(socket: &Path) -> Status {
    let Response::Status(status) = call_at(socket, &Request::Status).unwrap() else {
        panic!("no status");
    };
    *status
}

fn app(socket: &Path, id: &str) -> Option<AppEntry> {
    status(socket).apps.into_iter().find(|e| e.app.id == id)
}

fn done(response: Response) -> String {
    match response {
        Response::Done { message } => message,
        other => panic!("{other:?}"),
    }
}

fn shell(id: &str, script: &str) -> RegisteredApp {
    RegisteredApp {
        id: id.into(),
        name: format!("App {id}"),
        launch: Launch::Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: None,
            env: Vec::new(),
        },
        icon: None,
        openloop_runtime: true,
    }
}

/// A 32 × 16 opaque blue PNG.
fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 32, 16);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[0, 0, 255, 255].repeat(32 * 16))
        .unwrap();
    writer.finish().unwrap();
    bytes
}

/// The port the instance's log says its headset listener took.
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

#[test]
fn the_library_is_served_to_the_app_and_the_headset() {
    let dir = std::env::temp_dir().join(format!("openloopd-library-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("runtime.json"), "{}").unwrap();
    fs::write(dir.join("icon.png"), png()).unwrap();
    let pictured = RegisteredApp {
        icon: Some(dir.join("icon.png")),
        ..shell("pictured", "exit 0")
    };
    openloop_control::save_apps_to(&dir.join("apps.json"), std::slice::from_ref(&pictured))
        .unwrap();
    let _instance = start(&dir);
    let socket = dir.join("control.sock");
    wait_until("the control socket never appeared", || socket.exists());

    let listed = app(&socket, "pictured").expect("loaded from the file");
    assert_eq!(listed.app, pictured);
    assert!(!listed.running && listed.pid.is_none());
    let Response::Icon { size, rgba } = call_at(
        &socket,
        &Request::AppIcon {
            id: "pictured".into(),
        },
    )
    .unwrap() else {
        panic!("no icon");
    };
    assert_eq!((size, rgba.len()), (128, 128 * 128 * 4));
    assert_eq!(&rgba[64 * 128 * 4..64 * 128 * 4 + 4], [0, 0, 255, 255]);
    assert_eq!(&rgba[..4], [0, 0, 0, 0], "letterboxed");

    let refused = call_at(
        &socket,
        &Request::RegisterApp {
            app: shell("Not An Id", ""),
        },
    )
    .unwrap();
    assert!(matches!(refused, Response::Error { .. }), "{refused:?}");
    done(
        call_at(
            &socket,
            &Request::RegisterApp {
                app: shell(
                    "sleeper",
                    "echo \"runtime $XR_RUNTIME_JSON\"; exec sleep 30",
                ),
            },
        )
        .unwrap(),
    );
    let missing = RegisteredApp {
        launch: Launch::Command {
            program: dir.join("missing"),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        },
        ..shell("missing", "")
    };
    done(call_at(&socket, &Request::RegisterApp { app: missing }).unwrap());
    let saved = openloop_control::load_apps_from(&dir.join("apps.json")).unwrap();
    assert_eq!(
        saved.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["pictured", "sleeper", "missing"]
    );

    let headset = FakeHeadset::connect(Config::new(headset_port(&dir))).unwrap();
    assert!(
        headset.wait_for(Duration::from_secs(10), |r| r.library.apps.len() == 3
            && !r.library.icons.is_empty()),
        "{:?}",
        headset.report().library
    );
    let report = headset.report();
    let number = |name: &str| {
        report
            .library
            .apps
            .iter()
            .find(|a| a.name == name)
            .unwrap()
            .id
    };
    let (pictured_n, sleeper_n, missing_n) = (
        number("App pictured"),
        number("App sleeper"),
        number("App missing"),
    );
    assert_eq!(report.library.icons.len(), 1, "only one app has an icon");
    assert_eq!(report.library.icons[0].id, pictured_n);
    assert_eq!(report.library.icons[0].size, 128);

    let started = done(
        call_at(
            &socket,
            &Request::LaunchApp {
                id: "sleeper".into(),
            },
        )
        .unwrap(),
    );
    assert!(
        started.starts_with("Started App sleeper (pid "),
        "{started}"
    );
    let running = app(&socket, "sleeper").unwrap();
    assert!(running.running && running.pid.is_some() && !running.in_front);
    assert!(
        headset.wait_for(Duration::from_secs(5), |r| r
            .library
            .apps
            .iter()
            .any(|a| a.id == sleeper_n && a.running)),
        "the headset hears it runs"
    );
    let refused = call_at(
        &socket,
        &Request::RemoveApp {
            id: "sleeper".into(),
        },
    )
    .unwrap();
    assert!(matches!(refused, Response::Error { .. }), "{refused:?}");

    headset.act(Action::Launch(sleeper_n));
    assert!(
        headset.wait_for(Duration::from_secs(5), |r| r
            .library
            .notices
            .iter()
            .any(|n| n.id == sleeper_n && n.text.contains("no OpenXR session"))),
        "a running app with no session cannot be put in front, and the wearer is told"
    );
    assert!(
        app(&socket, "sleeper").unwrap().running,
        "and it was not started twice"
    );

    headset.act(Action::Launch(missing_n));
    assert!(
        headset.wait_for(Duration::from_secs(5), |r| r
            .library
            .notices
            .iter()
            .any(|n| n.id == missing_n)),
        "a failed launch is told to the wearer"
    );
    assert!(app(&socket, "missing").unwrap().last_error.is_some());

    headset.act(Action::Stop(sleeper_n));
    wait_until("the headset's stop did not end it", || {
        !app(&socket, "sleeper").unwrap().running
    });
    assert_eq!(app(&socket, "sleeper").unwrap().last_error, None);
    let log = fs::read_to_string(dir.join("app-logs/sleeper.log")).unwrap();
    assert!(
        log.contains(&format!("runtime {}", dir.join("runtime.json").display())),
        "{log}"
    );

    done(
        call_at(
            &socket,
            &Request::RemoveApp {
                id: "sleeper".into(),
            },
        )
        .unwrap(),
    );
    assert!(app(&socket, "sleeper").is_none());
    assert!(
        headset.wait_for(Duration::from_secs(5), |r| r.library.apps.len() == 2),
        "the headset's list loses it"
    );
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_openloopd"))
            .arg("apps")
            .args(args)
            .env("OPENLOOP_CONTROL_SOCKET", &socket)
            .output()
            .unwrap()
    };
    let registered = cli(&[
        "register",
        "--id",
        "echo",
        "--name",
        "Echo",
        "--command",
        "echo",
        "--",
        "hello",
    ]);
    assert!(registered.status.success(), "{registered:?}");
    let listed = cli(&["list"]);
    let text = String::from_utf8_lossy(&listed.stdout);
    assert!(listed.status.success(), "{listed:?}");
    assert!(text.contains("pictured\tApp pictured\tstopped"), "{text}");
    assert!(text.contains("echo\tEcho\tstopped\t/"), "{text}");
    assert!(!cli(&["launch", "nobody"]).status.success());
    assert!(cli(&["remove", "echo"]).status.success());

    let report = headset.finish();
    assert!(report.passed, "{:?}", report.errors);
    assert!(report.library.apps.iter().any(|a| a.id == pictured_n));
}
