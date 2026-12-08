//! Wi-Fi in a test instance of `openloopd` (docs/ARCHITECTURE.md § Wi-Fi): a headset's iroh node
//! is refused until the headset pairs over USB, then browses, pictures and plays the wearer's
//! media over Wi-Fi exactly as over USB; `openloopd wifi` pairs a refused headset and unpairs
//! one, cutting its link. The fake headset speaks TCP, so a bridge carries its stream over QUIC.

#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::fs;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use openloop_fake_headset::{Config, FakeHeadset, Report};
use openloop_protocol::{MediaKind, MediaPrefs, Message};
use openloop_wifi::{Key, Node, Options};

const WAIT: Duration = Duration::from_secs(20);

struct Instance {
    child: Child,
    dir: PathBuf,
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if thread::panicking() {
            eprintln!(
                "openloopd's log: {}",
                self.dir.join("openloopd.log").display()
            );
        } else {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-y"])
        .args(args)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg {args:?}");
}

fn has_ffmpeg() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|tool| {
        Command::new(tool)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// A home folder of one 2 s movie.
#[rustfmt::skip]
fn make_home(home: &Path) {
    fs::create_dir_all(home.join("Videos")).unwrap();
    ffmpeg(&[
        "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=24",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
        "-t", "2", "-c:v", "libx264", "-preset", "ultrafast", "-g", "24", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-ac", "2",
        home.join("Videos/Clip.mkv").to_str().unwrap(),
    ]);
}

fn start(dir: &Path) -> Instance {
    let home = dir.join("home");
    make_home(&home);
    fs::create_dir_all(dir.join("mounts")).unwrap();
    let log = fs::File::create(dir.join("openloopd.log")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_openloopd"))
        .arg("--service")
        .arg(if cfg!(target_os = "macos") {
            format!("dev.openloop.test.wifi.{}", std::process::id())
        } else {
            dir.join("runtime.sock").to_string_lossy().into_owned()
        })
        .args(["--usb-port", "0", "--no-adb", "--no-ncm", "--audio", "off"])
        .args(["--wifi-port", "0"])
        .arg("--reports")
        .arg(dir.join("sessions"))
        .arg("--audio-state")
        .arg(dir.join("audio-state"))
        .arg("--app-logs")
        .arg(dir.join("app-logs"))
        .env("HOME", &home)
        .env("OPENLOOP_MEDIA_CACHE", dir.join("cache"))
        .env("OPENLOOP_MEDIA_MOUNTS", dir.join("mounts"))
        .env("OPENLOOP_WIFI_STATE", dir.join("wifi"))
        .env("OPENLOOP_CONTROL_SOCKET", dir.join("control.sock"))
        .env("OPENLOOP_SETTINGS", dir.join("settings.json"))
        .env("OPENLOOP_APPS", dir.join("apps.json"))
        .env("OPENLOOP_TELEMETRY", dir.join("telemetry"))
        .env_remove("OPENLOOP_USB_PORT")
        .env_remove("OPENLOOP_AUDIO")
        .env_remove("OPENLOOP_NCM")
        .env_remove("OPENLOOP_WIFI")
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

/// The first line of the log that `find` reads something from.
fn from_log<T>(dir: &Path, what: &str, find: impl Fn(&str) -> Option<T>) -> T {
    let mut found = None;
    wait_until(what, || {
        let log = fs::read_to_string(dir.join("openloopd.log")).unwrap_or_default();
        found = log.lines().find_map(&find);
        found.is_some()
    });
    found.unwrap()
}

/// `openloopd wifi <args>` against the test instance: its output, and whether it succeeded.
fn wifi_cli(dir: &Path, args: &[&str]) -> (String, bool) {
    let out = Command::new(env!("CARGO_BIN_EXE_openloopd"))
        .arg("wifi")
        .args(args)
        .env("OPENLOOP_CONTROL_SOCKET", dir.join("control.sock"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (text, out.status.success())
}

fn headset_node() -> Node {
    Node::start(Options {
        secret: fresh_secret(),
        port: None,
        allow: None,
        advertise: None,
        discover: false,
        loopback: true,
    })
    .unwrap()
}

fn fresh_secret() -> [u8; 32] {
    let dir = std::env::temp_dir().join(format!(
        "openloopd-wifi-key-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    let secret = openloop_wifi::secret_in(&dir.join("key")).unwrap();
    fs::remove_dir_all(dir).unwrap();
    secret
}

/// Carries each TCP connection to `listener` over its own Wi-Fi link to the Mac, as the Quest
/// client's network thread would; counts the links the Mac refused.
fn bridge(
    listener: TcpListener,
    node: Arc<Node>,
    mac: Key,
    at: std::net::SocketAddr,
) -> Arc<AtomicUsize> {
    let refused = Arc::new(AtomicUsize::new(0));
    let counted = refused.clone();
    thread::spawn(move || {
        for tcp in listener.incoming() {
            let Ok(tcp) = tcp else { return };
            let link = match node.dial(mac, &[at], Duration::from_secs(5)) {
                Ok(link) => link,
                Err(e) => {
                    if e.kind() == io::ErrorKind::PermissionDenied {
                        counted.fetch_add(1, Ordering::SeqCst);
                    }
                    let _ = tcp.shutdown(Shutdown::Both);
                    continue;
                }
            };
            let (mut from_mac, mut to_mac, closer) = (link.reader, link.writer, link.closer);
            let (mut from_tcp, mut to_tcp) = (tcp.try_clone().unwrap(), tcp);
            let uplink = {
                let closer = closer.clone();
                thread::spawn(move || {
                    let mut buf = vec![0; 64 << 10];
                    while let Ok(n) = from_tcp.read(&mut buf) {
                        if n == 0 || to_mac.write_all(&buf[..n]).is_err() {
                            break;
                        }
                    }
                    closer.close();
                })
            };
            let mut buf = vec![0; 256 << 10];
            while let Ok(n) = from_mac.read(&mut buf) {
                if n == 0 || to_tcp.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            if closer.refused() {
                counted.fetch_add(1, Ordering::SeqCst);
            }
            closer.close();
            let _ = to_tcp.shutdown(Shutdown::Both);
            let _ = uplink.join();
        }
    });
    refused
}

fn waited(headset: &FakeHeadset, what: &str, done: impl FnMut(&Report) -> bool) -> Report {
    assert!(
        headset.wait_for(WAIT, done),
        "{what}: {:#?}",
        headset.report()
    );
    headset.report()
}

#[test]
fn a_headset_paired_over_usb_plays_the_wearers_media_over_wifi() {
    if !has_ffmpeg() {
        eprintln!("skipped: ffmpeg and ffprobe are not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("openloopd-wifi-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let instance = start(&dir);
    let usb_port: u16 = from_log(&dir, "no USB listener", |line| {
        line.split("headset listener on 127.0.0.1:")
            .nth(1)?
            .trim()
            .parse()
            .ok()
    });
    let (wifi_port, mac): (u16, Key) = from_log(&dir, "Wi-Fi never started", |line| {
        let mut words = line.split("Wi-Fi on UDP port ").nth(1)?.split_whitespace();
        let port = words.next()?.parse().ok()?;
        let key = words.nth(1)?.parse().ok()?;
        Some((port, key))
    });
    // Wi-Fi starts before the control API, which `openloopd wifi` needs.
    from_log(&dir, "no control API", |line| {
        line.contains("control API on ").then_some(())
    });
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], wifi_port));
    let node = Arc::new(headset_node());

    // Not paired: refused.
    let mut byte = [0; 1];
    match node.dial(mac, &[at], Duration::from_secs(5)) {
        Ok(mut link) => {
            let _ = link.writer.write_all(b"hello");
            link.reader.set_timeout(Some(Duration::from_secs(5)));
            assert!(!matches!(link.reader.read(&mut byte), Ok(n) if n > 0));
            assert!(link.closer.refused(), "an unpaired headset is refused");
        }
        Err(e) => assert_eq!(e.kind(), io::ErrorKind::PermissionDenied),
    }
    let (status, ok) = wifi_cli(&dir, &[]);
    assert!(
        ok && status.contains("Refused lately") && status.contains(&node.key().short()),
        "{status}"
    );

    // Paired over USB, which tells the headset how to reach the Mac.
    let usb = FakeHeadset::connect(Config::new(usb_port)).unwrap();
    assert!(usb.send(&Message::PairWifi { key: node.key().0 }));
    let report = waited(&usb, "no WifiHost", |r| !r.wifi_hosts.is_empty());
    let host = &report.wifi_hosts[0];
    assert_eq!(host.key, mac.to_string());
    assert!(!host.name.is_empty());
    drop(usb);
    let (status, _) = wifi_cli(&dir, &[]);
    assert!(
        status.contains("Paired:") && !status.contains("Refused lately"),
        "{status}"
    );

    // Over Wi-Fi: the places, a folder, a picture and a movie.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let bridged = listener.local_addr().unwrap().port();
    let refused = bridge(listener, node.clone(), mac, at);
    let headset = FakeHeadset::connect(Config::new(bridged)).unwrap();
    from_log(&dir, "the Wi-Fi link never came up", |line| {
        line.contains("headset connected over Wi-Fi").then_some(())
    });
    assert!(headset.send(&Message::BrowseMedia {
        request: 1,
        path: String::new(),
    }));
    let home = dir.join("home").canonicalize().unwrap();
    let videos = home.join("Videos").to_string_lossy().into_owned();
    assert!(headset.send(&Message::BrowseMedia {
        request: 2,
        path: videos.clone(),
    }));
    let report = waited(&headset, "no listings", |r| r.media.listings.len() >= 2);
    let places: Vec<&str> = report.media.listings[0]
        .entries
        .iter()
        .map(|e| e.0.as_str())
        .collect();
    assert_eq!(places, ["Home", "Videos"]);
    let entries = &report.media.listings[1].entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].0.as_str(), entries[0].1),
        ("Clip.mkv", MediaKind::Video.code())
    );
    let clip = format!("{videos}/Clip.mkv");
    assert!(headset.send(&Message::FetchPicture {
        request: 3,
        path: clip.clone(),
        size: 320,
    }));
    let report = waited(&headset, "no picture", |r| !r.media.pictures.is_empty());
    assert_eq!(report.media.pictures[0].size, Some((320, 180)));

    let asked = Instant::now();
    assert!(headset.send(&Message::PlayMedia {
        path: clip,
        start_ms: 0,
        prefs: MediaPrefs::default(),
    }));
    let report = waited(&headset, "the movie never ended", |r| {
        !r.media.ended.is_empty()
    });
    assert!(
        asked.elapsed() > Duration::from_millis(1800),
        "played in real time"
    );
    let session = report.media.started[0].session;
    let frames = report
        .media
        .frames
        .iter()
        .filter(|f| f.session == session)
        .count();
    assert!(
        (46..=48).contains(&frames),
        "2 s at 24 frames a second: {frames}"
    );
    let sound = report.audio.streams.last().unwrap();
    assert!((sound.frequency_hz - 440.0).abs() < 2.0, "{sound:?}");
    assert_eq!(report.audio.missing_frames, 0, "{:?}", report.audio);
    assert_eq!(report.audio.late_packets, 0, "{:?}", report.audio);
    assert!(report.passed, "{:#?}", report.errors);

    // Unpaired: its link is cut and it is refused from then on.
    let (said, ok) = wifi_cli(&dir, &["forget", &node.key().short()]);
    assert!(ok && said.contains("Unpaired"), "{said}");
    wait_until("the unpaired headset's link was never cut", || {
        refused.load(Ordering::SeqCst) > 0
    });
    wait_until("the unpaired headset was never refused again", || {
        wifi_cli(&dir, &[]).0.contains("Refused lately")
    });
    let link = headset.report().link;
    assert!(link.drops >= 1, "{link:?}");
    drop(headset);

    // Paired again by the person at the Mac, as the one headset refused lately.
    let (said, ok) = wifi_cli(&dir, &["pair"]);
    assert!(ok && said.contains("Paired headset"), "{said}");
    let mut link = node.dial(mac, &[at], Duration::from_secs(5)).unwrap();
    let mut hello = Vec::new();
    openloop_protocol::encode_framed(
        &Message::ClientHello(openloop_protocol::ClientHello {
            version: openloop_protocol::PROTOCOL_VERSION,
            profile: openloop_fake_headset::quest_3(),
        }),
        &mut hello,
    );
    link.writer.write_all(&hello).unwrap();
    link.reader.set_timeout(Some(Duration::from_secs(5)));
    assert!(
        matches!(link.reader.read(&mut byte), Ok(1)),
        "a ping, once paired again"
    );
    drop(instance);
}
