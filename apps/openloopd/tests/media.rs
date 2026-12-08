//! The media service of a test instance of `openloopd` (docs/ARCHITECTURE.md § Media): a home
//! folder of movies, songs and a photo that `ffmpeg` makes, browsed, pictured and played by a
//! fake headset, and left exactly as it was found, access times included. Without `ffmpeg` the
//! test says so and passes.

#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::fs::{self, FileTimes};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use openloop_fake_headset::{Config, FakeHeadset, Report};
use openloop_protocol::{
    MediaControl, MediaHealth, MediaKind, MediaPrefs, Message, QualityReason, Resolution,
    StreamQuality,
};

struct Instance {
    child: Child,
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The test's folders, removed when it ends; after a failure the log stays in `dir`.
struct Folders {
    dir: PathBuf,
    home: PathBuf,
}

impl Drop for Folders {
    fn drop(&mut self) {
        if self.home.starts_with("/dev/shm") {
            let _ = fs::remove_dir_all(self.home.parent().unwrap());
        }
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
    let deadline = Instant::now() + Duration::from_secs(20);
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

/// A home folder of a movie with subtitles, one ffmpeg must convert, an album and a photo.
#[rustfmt::skip]
fn make_home(home: &Path, scratch: &Path) {
    for dir in ["Videos/.hidden", "Music/Album", "Pictures"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    fs::create_dir_all(scratch).unwrap();
    let srt = scratch.join("clip.srt");
    fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,500\n<i>Hello</i> there\n\n").unwrap();
    let clip = home.join("Videos/Clip.mkv");
    ffmpeg(&[
        "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=24",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
        "-i", srt.to_str().unwrap(),
        "-t", "3", "-map", "0:v", "-map", "1:a", "-map", "2:s",
        "-c:v", "libx264", "-preset", "ultrafast", "-g", "24", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-ac", "2", "-c:s", "srt", "-disposition:s:0", "default",
        clip.to_str().unwrap(),
    ]);
    fs::copy(&clip, home.join("Videos/.hidden/Secret.mkv")).unwrap();
    fs::copy(&clip, scratch.join("Outside.mkv")).unwrap();
    ffmpeg(&[
        "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25",
        "-f", "lavfi", "-i", "sine=frequency=600:sample_rate=44100",
        "-t", "2", "-c:v", "mpeg4", "-q:v", "5", "-c:a", "mp3", "-ac", "2",
        home.join("Videos/Old.avi").to_str().unwrap(),
    ]);
    let cover = scratch.join("cover.png");
    ffmpeg(&["-f", "lavfi", "-i", "color=c=red:size=300x300", "-frames:v", "1", cover.to_str().unwrap()]);
    ffmpeg(&[
        "-f", "lavfi", "-i", "sine=frequency=300:sample_rate=44100", "-i", cover.to_str().unwrap(),
        "-t", "1.5", "-map", "0:a", "-map", "1:v", "-c:a", "libmp3lame", "-c:v", "mjpeg",
        "-disposition:v", "attached_pic", "-metadata", "title=First Song",
        "-metadata", "artist=Test Band", "-metadata", "album=Test Album",
        home.join("Music/Album/01 First.mp3").to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-f", "lavfi", "-i", "sine=frequency=500:sample_rate=48000", "-t", "1.5", "-ac", "2",
        home.join("Music/Album/02 Second.flac").to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-f", "lavfi", "-i", "color=c=blue:size=200x200", "-frames:v", "1",
        home.join("Music/Album/cover.jpg").to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-f", "lavfi", "-i", "testsrc2=size=1600x1200", "-frames:v", "1",
        home.join("Pictures/Photo.jpg").to_str().unwrap(),
    ]);
}

/// Every file and folder under `dir`, itself included.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut seen = vec![dir.to_owned()];
    let mut pending = vec![dir.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if fs::symlink_metadata(&path).unwrap().is_dir() {
                pending.push(path.clone());
            }
            seen.push(path);
        }
    }
    seen.sort();
    seen
}

/// Sets each path's access time well before its modification, so any read that is not
/// `O_NOATIME` moves it, even under `relatime`.
fn age(paths: &[PathBuf]) {
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    for path in paths {
        fs::File::open(path)
            .unwrap()
            .set_times(FileTimes::new().set_accessed(long_ago))
            .unwrap();
    }
}

/// A path as `lstat`, which changes nothing, finds it.
#[derive(Debug, PartialEq)]
struct Stamp {
    path: PathBuf,
    size: u64,
    modified: (i64, i64),
    accessed: Option<(i64, i64)>,
}

/// Each path's stamp; access times only where `accessed`.
fn times(paths: &[PathBuf], accessed: bool) -> Vec<Stamp> {
    paths
        .iter()
        .map(|path| {
            let meta = fs::symlink_metadata(path).unwrap();
            Stamp {
                path: path.clone(),
                size: meta.len(),
                modified: (meta.mtime(), meta.mtime_nsec()),
                accessed: accessed.then(|| (meta.atime(), meta.atime_nsec())),
            }
        })
        .collect()
}

/// Where the home folder goes: /dev/shm on Linux, whose reads move access times where /tmp
/// is often mounted `noatime`, so a read that should not have moved one shows.
fn home_dir(dir: &Path) -> PathBuf {
    let shm = Path::new("/dev/shm");
    if cfg!(target_os = "linux") && shm.is_dir() {
        shm.join(dir.file_name().unwrap()).join("home")
    } else {
        dir.join("home")
    }
}

/// Reading a file in `dir` moves its access time, so the test can see one moved. On macOS,
/// which has no `O_NOATIME`, reads may move them anyway, and they are not compared.
fn reads_move_access_times(dir: &Path) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let canary = dir.join("canary");
    fs::write(&canary, b"x").unwrap();
    age(std::slice::from_ref(&canary));
    let before = fs::metadata(&canary).unwrap().atime();
    fs::read(&canary).unwrap();
    let moved = fs::metadata(&canary).unwrap().atime() != before;
    fs::remove_file(&canary).unwrap();
    moved
}

fn start(dir: &Path, home: &Path) -> Instance {
    let log = fs::File::create(dir.join("openloopd.log")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_openloopd"))
        .arg("--service")
        .arg(if cfg!(target_os = "macos") {
            format!("dev.openloop.test.media.{}", std::process::id())
        } else {
            dir.join("runtime.sock").to_string_lossy().into_owned()
        })
        .args(["--usb-port", "0", "--no-adb", "--no-ncm", "--audio", "off"])
        .arg("--reports")
        .arg(dir.join("sessions"))
        .arg("--audio-state")
        .arg(dir.join("audio-state"))
        .arg("--app-logs")
        .arg(dir.join("app-logs"))
        .env("HOME", home)
        .env("OPENLOOP_MEDIA_CACHE", dir.join("cache"))
        .env("OPENLOOP_MEDIA_MOUNTS", dir.join("mounts"))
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
    Instance { child }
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

fn waited(headset: &FakeHeadset, what: &str, done: impl FnMut(&Report) -> bool) -> Report {
    assert!(
        headset.wait_for(Duration::from_secs(20), done),
        "{what}: {:#?}",
        headset.report().media
    );
    headset.report()
}

fn browse(
    headset: &FakeHeadset,
    request: u32,
    path: &str,
) -> openloop_fake_headset::report::ListingEvent {
    assert!(headset.send(&Message::BrowseMedia {
        request,
        path: path.to_owned(),
    }));
    let report = waited(headset, "no listing", |r| {
        r.media.listings.iter().any(|l| l.request == request)
    });
    report
        .media
        .listings
        .into_iter()
        .find(|l| l.request == request)
        .unwrap()
}

fn picture(
    headset: &FakeHeadset,
    request: u32,
    path: &Path,
    size: u16,
) -> openloop_fake_headset::report::PictureEvent {
    assert!(headset.send(&Message::FetchPicture {
        request,
        path: path.to_string_lossy().into_owned(),
        size,
    }));
    let report = waited(headset, "no picture", |r| {
        r.media.pictures.iter().any(|p| p.request == request)
    });
    report
        .media
        .pictures
        .into_iter()
        .find(|p| p.request == request)
        .unwrap()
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

#[test]
fn the_wearers_media_is_browsed_pictured_and_played_and_never_changed() {
    if !has_ffmpeg() {
        eprintln!("skipped: ffmpeg and ffprobe are not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("openloopd-media-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let home = home_dir(&dir);
    let _ = fs::remove_dir_all(&home);
    let _folders = Folders {
        dir: dir.clone(),
        home: home.clone(),
    };
    make_home(&home, &dir.join("scratch"));
    fs::create_dir_all(dir.join("mounts")).unwrap();
    let home = home.canonicalize().unwrap();
    let accessed = reads_move_access_times(&home);
    if !accessed {
        eprintln!("access times are not compared: reads here do not move them");
    }
    let paths = walk(&home);
    age(&paths);
    let before = times(&paths, accessed);
    let instance = start(&dir, &home);
    let headset = FakeHeadset::connect(Config::new(headset_port(&dir))).unwrap();

    let places = browse(&headset, 1, "");
    let names: Vec<(&str, u8)> = places
        .entries
        .iter()
        .map(|(name, kind, _)| (name.as_str(), *kind))
        .collect();
    let folder = MediaKind::Folder.code();
    assert_eq!(
        names,
        [
            ("Home", folder),
            ("Pictures", folder),
            ("Videos", folder),
            ("Music", folder)
        ],
        "the well-known folders that exist, and no drives: {places:?}"
    );

    let videos = browse(&headset, 2, &home.join("Videos").to_string_lossy());
    let names: Vec<&str> = videos.entries.iter().map(|(n, _, _)| n.as_str()).collect();
    assert_eq!(names, ["Clip.mkv", "Old.avi"], "hidden folders stay hidden");
    assert_eq!(videos.parent, home.to_string_lossy());
    let album = browse(&headset, 3, &home.join("Music/Album").to_string_lossy());
    let names: Vec<&str> = album.entries.iter().map(|(n, _, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["01 First.mp3", "02 Second.flac"],
        "an album's cover is its songs' picture, not an entry"
    );
    for (request, path) in [
        (4, "/etc"),
        (5, &*home.join("Videos/.hidden").to_string_lossy()),
    ] {
        let refused = browse(&headset, request, path);
        assert!(
            refused.entries.is_empty() && refused.note.contains("is not in the home folder"),
            "{refused:?}"
        );
    }

    let photo = picture(&headset, 10, &home.join("Pictures/Photo.jpg"), 256);
    assert_eq!((photo.size, photo.note.as_str()), (Some((256, 192)), ""));
    let frame = picture(&headset, 11, &home.join("Videos/Clip.mkv"), 320);
    assert_eq!(frame.size, Some((320, 180)), "{frame:?}");
    let embedded = picture(&headset, 12, &home.join("Music/Album/01 First.mp3"), 128);
    assert_eq!(embedded.size, Some((128, 128)), "{embedded:?}");
    let folder_art = picture(&headset, 13, &home.join("Music/Album/02 Second.flac"), 512);
    assert_eq!(
        folder_art.size,
        Some((200, 200)),
        "never larger than the art: {folder_art:?}"
    );
    let refused = picture(&headset, 14, Path::new("/etc/passwd"), 128);
    assert!(
        refused.bytes == 0 && !refused.note.is_empty(),
        "{refused:?}"
    );
    let cached = fs::read_dir(dir.join("cache")).unwrap().count();
    assert!(cached >= 4, "{cached} pictures cached");
    let again = picture(&headset, 15, &home.join("Pictures/Photo.jpg"), 256);
    assert_eq!(again.bytes, photo.bytes, "the cached picture");

    // A movie, played through.
    let clip = home.join("Videos/Clip.mkv").to_string_lossy().into_owned();
    let asked = Instant::now();
    assert!(headset.send(&Message::PlayMedia {
        path: clip.clone(),
        start_ms: 0,
        prefs: MediaPrefs::default(),
    }));
    let report = waited(&headset, "the movie never ended", |r| {
        !r.media.ended.is_empty()
    });
    let took = asked.elapsed();
    assert!(
        took > Duration::from_millis(2800) && took < Duration::from_secs(8),
        "a 3 s movie plays in real time: {took:?}"
    );
    let media = &report.media;
    let started = &media.started[0];
    assert_eq!(
        (started.path.as_str(), started.title.as_str(), started.track),
        (clip.as_str(), "Clip", 0)
    );
    let session = started.session;
    let (codec, width, height, config) = started.video.unwrap();
    assert_eq!((codec, width, height), (1, 640, 360));
    assert!(config > 0, "the decoder's parameter sets");
    assert_eq!(media.ended[0].session, session);
    assert_eq!(media.ended[0].note, "");
    let frames: Vec<_> = media
        .frames
        .iter()
        .filter(|f| f.session == session)
        .collect();
    assert!(
        frames[0].keyframe && frames[0].pts_us == 0,
        "{:?}",
        frames[0]
    );
    assert!(
        (70..=72).contains(&frames.len()),
        "3 s at 24 frames a second: {}",
        frames.len()
    );
    let clock = &media.clocks[0];
    assert_eq!(
        (clock.session, clock.position_us, clock.paused),
        (session, 0, false)
    );
    assert!(
        clock.presented_at_ns > clock.at_client_ns,
        "the first picture is shown after it can arrive"
    );
    assert_eq!(media.cues.len(), 1);
    let cue = &media.cues[0];
    assert_eq!(
        (cue.start_us, cue.end_us, cue.text.as_str()),
        (1_000_000, 2_500_000, "Hello there")
    );
    let sound = report.audio.streams.last().unwrap();
    assert!(sound.stream >= 0x8000, "a media stream: {sound:?}");
    assert!(
        (sound.frequency_hz - 440.0).abs() < 2.0 && sound.frames >= 3 * 48_000 - 1024,
        "the movie's tone, whole: {sound:?}"
    );
    assert_eq!(report.audio.missing_frames, 0, "{:?}", report.audio);
    assert_eq!(report.audio.late_packets, 0, "{:?}", report.audio);

    // Paused, resumed and sought.
    assert!(headset.send(&Message::PlayMedia {
        path: clip.clone(),
        start_ms: 0,
        prefs: MediaPrefs::default(),
    }));
    let report = waited(&headset, "no second playback", |r| {
        r.media.clocks.iter().any(|c| c.session > session)
    });
    let second = report.media.started.last().unwrap().session;
    thread::sleep(Duration::from_millis(1200));
    let control = |control| {
        assert!(headset.send(&Message::ControlMedia {
            session: second,
            control,
        }));
    };
    control(MediaControl::Pause);
    let report = waited(&headset, "never paused", |r| {
        r.media
            .clocks
            .iter()
            .any(|c| c.session == second && c.paused)
    });
    let paused = report
        .media
        .clocks
        .iter()
        .find(|c| c.session == second && c.paused)
        .unwrap()
        .clone();
    assert!(
        (500_000..=1_500_000).contains(&paused.position_us),
        "paused about a second in: {paused:?}"
    );
    thread::sleep(Duration::from_millis(300));
    let frames_then = headset.report().audio.frames;
    thread::sleep(Duration::from_millis(700));
    assert_eq!(
        headset.report().audio.frames,
        frames_then,
        "no sound while paused"
    );
    control(MediaControl::Resume);
    waited(&headset, "never resumed", |r| {
        r.media
            .clocks
            .iter()
            .any(|c| c.session == second && !c.paused && c.position_us == paused.position_us)
    });
    control(MediaControl::Seek { position_ms: 2_000 });
    let report = waited(&headset, "the seek never ended", |r| {
        r.media.ended.iter().any(|e| e.session == second)
    });
    let sought = report
        .media
        .clocks
        .iter()
        .find(|c| c.session == second && c.segment == 2)
        .unwrap();
    assert_eq!((sought.position_us, sought.paused), (2_000_000, false));
    let first_after = report
        .media
        .frames
        .iter()
        .find(|f| f.session == second && f.segment == 2)
        .unwrap();
    assert!(
        first_after.keyframe && first_after.pts_us == 2_000_000,
        "a segment starts at a keyframe: {first_after:?}"
    );

    // An album, a song after another.
    let first_song = home
        .join("Music/Album/01 First.mp3")
        .to_string_lossy()
        .into_owned();
    assert!(headset.send(&Message::PlayMedia {
        path: first_song.clone(),
        start_ms: 0,
        prefs: MediaPrefs::default(),
    }));
    let report = waited(&headset, "the album never ended", |r| {
        r.media.ended.iter().any(|e| e.session > second)
    });
    let songs: Vec<_> = report
        .media
        .started
        .iter()
        .filter(|s| s.session > second)
        .collect();
    assert_eq!(songs.len(), 2, "{songs:?}");
    assert_eq!(
        (
            songs[0].title.as_str(),
            songs[0].artist.as_str(),
            songs[0].track,
            songs[0].tracks
        ),
        ("First Song", "Test Band", 1, 2)
    );
    assert_eq!(songs[0].path, first_song);
    assert!(
        songs[0].video.is_none(),
        "the cover is a picture, not a video"
    );
    assert_eq!((songs[1].title.as_str(), songs[1].track), ("02 Second", 2));
    assert_eq!(songs[1].session, songs[0].session + 1);
    let tones: Vec<f64> = report.audio.streams[report.audio.streams.len() - 2..]
        .iter()
        .map(|s| s.frequency_hz.round())
        .collect();
    assert_eq!(tones, [300.0, 500.0]);

    // A movie the headset cannot decode, converted on the way.
    assert!(headset.send(&Message::PlayMedia {
        path: home.join("Videos/Old.avi").to_string_lossy().into_owned(),
        start_ms: 0,
        prefs: MediaPrefs::default(),
    }));
    let last = songs[1].session;
    let report = waited(&headset, "the converted movie never ended", |r| {
        r.media.ended.iter().any(|e| e.session > last)
    });
    let converted = report.media.started.last().unwrap();
    assert_eq!(
        converted.video.map(|v| (v.0, v.1, v.2)),
        Some((1, 320, 240))
    );
    assert_eq!(report.media.ended.last().unwrap().note, "");
    let pictures = report
        .media
        .frames
        .iter()
        .filter(|f| f.session == converted.session)
        .count();
    assert!(
        (48..=52).contains(&pictures),
        "2 s at 25 frames a second: {pictures}"
    );

    // Nothing that is not media, and nothing outside the places, is played.
    assert!(
        headset.send(&Message::PlayMedia {
            path: home
                .join("Pictures/Photo.jpg")
                .to_string_lossy()
                .into_owned(),
            start_ms: 0,
            prefs: MediaPrefs::default(),
        })
    );
    waited(&headset, "a photo was played", |r| {
        r.media
            .ended
            .last()
            .is_some_and(|e| e.note.contains("not a movie or a song"))
    });
    for movie in [
        dir.join("scratch/Outside.mkv"),
        home.join("Videos/.hidden/Secret.mkv"),
    ] {
        let path = movie.to_string_lossy().into_owned();
        assert!(headset.send(&Message::PlayMedia {
            path: path.clone(),
            start_ms: 0,
            prefs: MediaPrefs::default(),
        }));
        waited(&headset, "a movie outside the places was played", |r| {
            r.media.ended.last().is_some_and(|e| {
                e.note.starts_with(&path) && e.note.contains("is not in the home folder")
            })
        });
    }
    let report = headset.report();
    assert!(
        !report
            .media
            .started
            .iter()
            .any(|s| s.path.contains("Outside") || s.path.contains("Secret")),
        "{:#?}",
        report.media.started
    );
    assert!(report.passed, "{:#?}", report.errors);

    drop(headset);
    drop(instance);
    assert_eq!(
        times(&paths, accessed),
        before,
        "the media was read and never changed"
    );
    assert_eq!(walk(&home), paths, "nothing was added beside the media");
}

/// A movie `seconds` long of HEVC Main 10 PQ with HDR10 metadata, 23.976 frames a second.
#[rustfmt::skip]
fn make_hdr10(path: &Path, seconds: u32) {
    ffmpeg(&[
        "-f", "lavfi", "-i", "testsrc2=size=1920x804:rate=24000/1001",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
        "-t", &seconds.to_string(), "-pix_fmt", "yuv420p10le", "-c:v", "libx265",
        "-preset", "ultrafast",
        "-x265-params",
        "log-level=error:hdr10=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:\
         master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(40000000,50):\
         max-cll=1000,400:keyint=24",
        "-c:a", "aac", "-ac", "2",
        path.to_str().unwrap(),
    ]);
}

#[test]
fn hdr_goes_as_it_is_and_the_quality_follows_the_wearer_and_the_headset() {
    if !has_ffmpeg() {
        eprintln!("skipped: ffmpeg and ffprobe are not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("openloopd-media-hdr-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let home = home_dir(&dir);
    let _ = fs::remove_dir_all(&home);
    let _folders = Folders {
        dir: dir.clone(),
        home: home.clone(),
    };
    fs::create_dir_all(home.join("Videos")).unwrap();
    fs::create_dir_all(dir.join("mounts")).unwrap();
    let home = home.canonicalize().unwrap();
    let movie = home.join("Videos/HDR.mkv");
    make_hdr10(&movie, 40);
    let movie = movie.to_string_lossy().into_owned();
    let _instance = start(&dir, &home);
    let port = headset_port(&dir);

    // A headset that tone-maps PQ is sent the file's own pictures and what it needs to.
    let headset = FakeHeadset::connect(Config::new(port)).unwrap();
    assert!(headset.send(&Message::PlayMedia {
        path: movie.clone(),
        start_ms: 0,
        prefs: MediaPrefs::default(),
    }));
    let report = waited(&headset, "the movie never started", |r| {
        !r.media.clocks.is_empty()
    });
    let started = report.media.started[0].clone();
    let session = started.session;
    assert_eq!(started.video.map(|v| (v.0, v.1, v.2)), Some((2, 1920, 804)));
    let info = &started.video_info;
    assert_eq!(info.frame_rate, (24_000, 1001));
    assert_eq!(info.color, (9, 16, 9, 10));
    assert_eq!(info.mastering, Some((40_000_000, 50)));
    assert_eq!((info.max_cll, info.max_fall), (1000, 400));
    assert!(!info.transcoded, "{info:?}");
    assert_eq!(info.rung, Resolution::Original.code());

    // The wearer asks for 720p: the pictures change at the next segment, HDR kept.
    thread::sleep(Duration::from_millis(1500));
    assert!(headset.send(&Message::SetMediaQuality {
        session,
        quality: StreamQuality {
            resolution: Resolution::P720,
            max_kbps: 0,
        },
    }));
    let report = waited(&headset, "the pictures never changed", |r| {
        !r.media.videos.is_empty()
    });
    let video = &report.media.videos[0];
    assert_eq!((video.session, video.segment), (session, 2));
    assert_eq!((video.format.0, video.format.1), (2, 1280), "{video:?}");
    assert!(video.info.transcoded);
    assert_eq!(video.info.rung, Resolution::P720.code());
    assert_eq!(video.info.color.1, 16, "still PQ");
    assert_eq!(video.info.reason, QualityReason::Chosen.code());
    let report = waited(&headset, "no picture of the new segment", |r| {
        r.media.frames.iter().any(|f| f.segment == 2)
    });
    let at = report
        .media
        .clocks
        .iter()
        .find(|c| c.segment == 2)
        .unwrap()
        .position_us;
    assert!(
        (1_000_000..4_000_000).contains(&at),
        "it goes on from where it was: {at}"
    );

    // Back to Auto; a headset that lets a tenth of its pictures go is sent less.
    assert!(headset.send(&Message::SetMediaQuality {
        session,
        quality: StreamQuality::default(),
    }));
    let report = waited(&headset, "Auto never went back to the original", |r| {
        r.media.videos.len() >= 2
    });
    assert_eq!(
        report.media.videos[1].info.rung,
        Resolution::Original.code()
    );
    let segment = report.media.videos[1].segment;
    let behind = |second: u32| MediaHealth {
        session,
        segment,
        interval_ns: 1_000_000_000,
        received: 24,
        fed: 24,
        decoded: 24,
        shown: 21,
        passed: 3,
        buffered_ms: 400,
        at: openloop_protocol::ClientTime(i64::from(second)),
        ..MediaHealth::default()
    };
    let lowered = (0..20).any(|second| {
        assert!(headset.send(&Message::MediaHealth(behind(second))));
        headset.wait_for(Duration::from_secs(1), |r| r.media.videos.len() >= 3)
    });
    assert!(lowered, "{:#?}", headset.report().media.videos);
    let report = headset.report();
    let lower = &report.media.videos[2];
    assert_eq!(lower.info.reason, QualityReason::HeadsetBehind.code());
    assert_eq!(lower.info.rung, Resolution::P720.code());
    assert_eq!(lower.segment, segment + 1);
    assert!(report.passed, "{:#?}", report.errors);
    drop(headset);

    // A headset that does not tone-map is sent SDR, converted on the Mac.
    let mut config = Config::new(port);
    config.profile.hdr = 0;
    let sdr = FakeHeadset::connect(config).unwrap();
    assert!(sdr.send(&Message::PlayMedia {
        path: movie,
        start_ms: 0,
        prefs: MediaPrefs::default(),
    }));
    let report = waited(&sdr, "the SDR movie never started", |r| {
        !r.media.clocks.is_empty()
    });
    let started = &report.media.started[0];
    assert_eq!(started.video.map(|v| v.0), Some(1), "H.264");
    assert!(started.video_info.transcoded);
    assert_eq!(started.video_info.color, (1, 1, 1, 8));
    assert_eq!(sdr.report().errors, Vec::<String>::new());
}

/// A film of the wearer's, named by `OPENLOOP_FILM` on a drive under `/Volumes`, played for a
/// while by a fake headset that tone-maps HDR, then at 1080p: what the Mac sends of it, without
/// a headset. Run by hand: `OPENLOOP_FILM=… cargo test -p openloopd --test media -- --ignored`.
#[test]
#[ignore = "needs a film named by OPENLOOP_FILM"]
fn a_film_of_the_wearers_goes_as_it_is_then_at_1080p() {
    let Some(film) = std::env::var_os("OPENLOOP_FILM").map(PathBuf::from) else {
        eprintln!("skipped: OPENLOOP_FILM is not set");
        return;
    };
    let dir = std::env::temp_dir().join(format!("openloopd-film-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let home = dir.join("home");
    fs::create_dir_all(&home).unwrap();
    let mounts = film
        .ancestors()
        .find(|a| a.parent() == Some(Path::new("/Volumes")))
        .and_then(Path::parent)
        .expect("the film is on a drive under /Volumes");
    let log = fs::File::create(dir.join("openloopd.log")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_openloopd"))
        .arg("--service")
        .arg(format!("dev.openloop.test.film.{}", std::process::id()))
        .args(["--usb-port", "0", "--no-adb", "--no-ncm", "--audio", "off"])
        .arg("--reports")
        .arg(dir.join("sessions"))
        .arg("--audio-state")
        .arg(dir.join("audio-state"))
        .arg("--app-logs")
        .arg(dir.join("app-logs"))
        .env("HOME", &home)
        .env("OPENLOOP_MEDIA_CACHE", dir.join("cache"))
        .env("OPENLOOP_MEDIA_MOUNTS", mounts)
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
    let _instance = Instance { child };
    let headset = FakeHeadset::connect(Config::new(headset_port(&dir))).unwrap();
    assert!(headset.send(&Message::PlayMedia {
        path: film.to_string_lossy().into_owned(),
        start_ms: 600_000,
        prefs: MediaPrefs::default(),
    }));
    let report = waited(&headset, "the film never started", |r| {
        !r.media.clocks.is_empty()
    });
    let started = report.media.started[0].clone();
    eprintln!("started: {:?} {:?}", started.video, started.video_info);
    thread::sleep(Duration::from_secs(10));
    let report = headset.report();
    let frames: Vec<_> = report
        .media
        .frames
        .iter()
        .filter(|f| f.segment == 1)
        .collect();
    let bytes: usize = frames.iter().map(|f| f.bytes).sum();
    let span = frames.last().unwrap().pts_us - frames[0].pts_us;
    eprintln!(
        "segment 1: {} pictures over {:.2} s of the film, {:.1} Mb/s",
        frames.len(),
        span as f64 / 1e6,
        bytes as f64 * 8.0 / span.max(1) as f64
    );
    assert!(headset.send(&Message::SetMediaQuality {
        session: started.session,
        quality: StreamQuality {
            resolution: Resolution::P1080,
            max_kbps: 0,
        },
    }));
    let report = waited(&headset, "1080p never came", |r| {
        r.media.frames.iter().any(|f| f.segment == 2)
    });
    eprintln!("then: {:?}", report.media.videos);
    thread::sleep(Duration::from_secs(8));
    let report = headset.report();
    let frames: Vec<_> = report
        .media
        .frames
        .iter()
        .filter(|f| f.segment == 2)
        .collect();
    let bytes: usize = frames.iter().map(|f| f.bytes).sum();
    let span = frames.last().unwrap().pts_us - frames[0].pts_us;
    eprintln!(
        "segment 2: {} pictures over {:.2} s, {:.1} Mb/s",
        frames.len(),
        span as f64 / 1e6,
        bytes as f64 * 8.0 / span.max(1) as f64
    );
    let log = fs::read_to_string(dir.join("openloopd.log")).unwrap();
    for line in log.lines().filter(|l| l.contains("media:")) {
        eprintln!("{line}");
    }
    assert!(report.passed, "{:#?}", report.errors);
    let _ = fs::remove_dir_all(&dir);
}
