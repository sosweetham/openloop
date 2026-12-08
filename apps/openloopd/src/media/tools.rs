//! `ffmpeg` and `ffprobe`, which read every media file for `openloopd` (docs/ARCHITECTURE.md
//! § Media). A file reaches them only as their standard input, opened by
//! [`super::places::open`], and they may open nothing else: the `fd` protocol is the only one
//! allowed, so a playlist or a reference inside a file cannot lead them to another path.

use std::io::Read;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Keeps this much of a failed run's error output.
const STDERR_TAIL: usize = 2048;

#[derive(Clone, Debug)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    /// The GPU's encoder, for movies the headset cannot decode as they are and for a rung or a
    /// tone-mapped picture; `None` encodes on the CPU.
    pub encoder: Option<Encoder>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Encoder {
    /// VA-API on this render node; `main10` when it encodes HEVC Main 10 as well as H.264, so a
    /// conversion can keep HDR.
    Vaapi {
        node: PathBuf,
        main10: bool,
    },
    VideoToolbox,
}

impl Tools {
    /// Looks on `PATH`, then where Homebrew and distributions install them, since a service's
    /// `PATH` is short.
    pub fn find() -> Result<Tools, String> {
        let dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from))
            .collect();
        let find = |name: &str| {
            dirs.iter()
                .map(|d| d.join(name))
                .find(|p| executable(p))
                .ok_or_else(|| format!("{name} is not installed"))
        };
        let mut tools = Tools {
            ffmpeg: find("ffmpeg")?,
            ffprobe: find("ffprobe")?,
            encoder: None,
        };
        tools.encoder = tools.working_encoder();
        Ok(tools)
    }

    /// `ffmpeg` with the options every run takes; the input is standard input.
    pub fn ffmpeg(&self) -> Command {
        let mut command = Command::new(&self.ffmpeg);
        command.args(["-hide_banner", "-nostdin", "-v", "error"]);
        command
    }

    pub fn ffprobe(&self) -> Command {
        let mut command = Command::new(&self.ffprobe);
        command.args(["-v", "error"]);
        command
    }

    /// A GPU encoder that works, found by encoding two frames with each; for VA-API, two more
    /// as HEVC Main 10 say whether a conversion can keep HDR.
    fn working_encoder(&self) -> Option<Encoder> {
        let mut candidates = Vec::new();
        if cfg!(target_os = "macos") {
            candidates.push(Encoder::VideoToolbox);
        } else if let Ok(entries) = std::fs::read_dir("/dev/dri") {
            let mut nodes: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("renderD"))
                })
                .collect();
            nodes.sort();
            candidates.extend(nodes.into_iter().map(|node| Encoder::Vaapi {
                node,
                main10: false,
            }));
        }
        let found = candidates
            .into_iter()
            .find(|encoder| self.encodes(encoder, &encoder.encode_args("", 256)))?;
        let main10 = ["-vf", "format=p010,hwupload", "-c:v", "hevc_vaapi"]
            .into_iter()
            .chain(["-profile:v", "main10"])
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let main10 = matches!(found, Encoder::Vaapi { .. }) && self.encodes(&found, &main10);
        Some(match found {
            Encoder::Vaapi { node, .. } => Encoder::Vaapi { node, main10 },
            other => other,
        })
    }

    /// Whether `encoder` encodes two frames of a test picture with `args`.
    fn encodes(&self, encoder: &Encoder, args: &[String]) -> bool {
        let mut command = self.ffmpeg();
        encoder.device_args(&mut command);
        command
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=256x144:rate=25",
                "-frames:v",
                "2",
            ])
            .args(args)
            .args(["-f", "null", "-"])
            .stdin(Stdio::null());
        run(command, None, 0, Duration::from_secs(10)).is_ok()
    }
}

/// A file someone may run, as a search of `PATH` takes it.
fn executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

impl Encoder {
    /// What the log calls it.
    pub fn name(&self) -> &'static str {
        match self {
            Encoder::Vaapi { .. } => "VA-API",
            Encoder::VideoToolbox => "VideoToolbox",
        }
    }

    /// It encodes HEVC Main 10, so a conversion can keep HDR.
    pub fn keeps_hdr(&self) -> bool {
        match self {
            Encoder::Vaapi { main10, .. } => *main10,
            Encoder::VideoToolbox => true,
        }
    }

    /// What goes before the input.
    pub fn device_args(&self, command: &mut Command) {
        if let Encoder::Vaapi { node, .. } = self {
            command.arg("-vaapi_device").arg(node);
        }
    }

    /// The filters and encoder for a picture `width` across: `filters` (may be empty) run on the
    /// CPU first.
    pub fn encode_args(&self, filters: &str, width: u32) -> Vec<String> {
        let join = |last: &str| {
            if filters.is_empty() {
                last.to_owned()
            } else {
                format!("{filters},{last}")
            }
        };
        let mut args: Vec<String> = match self {
            Encoder::Vaapi { .. } => vec![
                "-vf".into(),
                join("format=nv12,hwupload"),
                "-c:v".into(),
                "h264_vaapi".into(),
            ],
            Encoder::VideoToolbox => vec![
                "-vf".into(),
                join("format=nv12"),
                "-c:v".into(),
                "h264_videotoolbox".into(),
            ],
        };
        if *self == Encoder::VideoToolbox {
            args.extend(gpu_rate(width).map(str::to_owned));
            // Encoded as it is watched: no holding pictures back to look ahead.
            args.extend(["-realtime", "1"].map(str::to_owned));
        }
        args
    }
}

/// The rate the GPU encodes a movie `width` across at when no rung sets one. VideoToolbox left
/// to itself holds an average with no ceiling and smears detail in busy scenes; a 4K picture has
/// four times the pixels of HD, so it gets twice the rate, and a peak and buffer let a hard scene
/// take more for a moment.
pub fn gpu_rate(width: u32) -> [&'static str; 6] {
    if width > 1920 {
        ["-b:v", "40M", "-maxrate", "60M", "-bufsize", "80M"]
    } else {
        ["-b:v", "20M", "-maxrate", "30M", "-bufsize", "40M"]
    }
}

/// Runs `command` with `input` as its standard input and returns what it wrote, or why it failed;
/// a run past `limit`, or that writes more than `most` bytes, is stopped.
pub fn run(
    mut command: Command,
    input: Option<OwnedFd>,
    most: usize,
    limit: Duration,
) -> Result<Vec<u8>, String> {
    if let Some(input) = input {
        command.stdin(Stdio::from(input));
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let program = program_name(command.get_program());
    let mut child = command
        .spawn()
        .map_err(|e| format!("{program} did not start: {e}"))?;
    let out = collect(child.stdout.take(), most);
    let err = drain(child.stderr.take(), STDERR_TAIL);
    let status = wait(&mut child, limit);
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    match (status, stdout) {
        (_, None) => Err(format!("{program} wrote more than {most} bytes")),
        (Some(status), Some(stdout)) if status.success() => Ok(stdout),
        (Some(status), _) => Err(failure(&program, &stderr, &status.to_string())),
        (None, _) => Err(format!("{program} took longer than {} s", limit.as_secs())),
    }
}

/// Reads `from` to its end on a thread of its own, or `None` once it holds more than `most`
/// bytes; the pipe then closes, and the writer fails rather than blocks.
fn collect(
    from: Option<impl Read + Send + 'static>,
    most: usize,
) -> thread::JoinHandle<Option<Vec<u8>>> {
    thread::spawn(move || {
        let mut kept = Vec::new();
        let Some(from) = from else {
            return Some(kept);
        };
        let bound = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
        from.take(bound).read_to_end(&mut kept).ok()?;
        (kept.len() <= most).then_some(kept)
    })
}

/// Waits for `child` until `limit`, then kills it; its status, or `None` if it was killed.
pub fn wait(child: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Reads `from` to its end on a thread of its own, keeping at most the last `keep` bytes.
pub fn drain(from: Option<impl Read + Send + 'static>, keep: usize) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut kept = Vec::new();
        let Some(mut from) = from else {
            return kept;
        };
        let mut buf = [0u8; 64 << 10];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 {
                break;
            }
            kept.extend_from_slice(&buf[..n]);
            if kept.len() > keep {
                kept.drain(..kept.len() - keep);
            }
        }
        kept
    })
}

/// The last line `program` wrote to its error output, or what became of it.
pub fn failure(program: &str, stderr: &[u8], status: &str) -> String {
    let text = String::from_utf8_lossy(stderr);
    match text.lines().rev().map(str::trim).find(|l| !l.is_empty()) {
        Some(line) => format!("{program}: {line}"),
        None => format!("{program} failed ({status})"),
    }
}

fn program_name(program: &std::ffi::OsStr) -> String {
    Path::new(program)
        .file_name()
        .map_or_else(|| program.to_string_lossy(), |n| n.to_string_lossy())
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_returns_its_output_or_its_last_error_line() {
        let mut ok = Command::new("sh");
        ok.args(["-c", "cat; echo done"]);
        let (read, write) = std::io::pipe().unwrap();
        drop(write);
        assert_eq!(
            run(ok, Some(read.into()), 64, Duration::from_secs(5)).unwrap(),
            b"done\n"
        );
        let mut bad = Command::new("sh");
        bad.args(["-c", "echo first >&2; echo 'the real reason' >&2; exit 3"]);
        assert_eq!(
            run(bad, None, 64, Duration::from_secs(5)).unwrap_err(),
            "sh: the real reason"
        );
    }

    #[test]
    fn a_run_past_its_limit_is_killed() {
        let mut slow = Command::new("sleep");
        slow.arg("30");
        let started = Instant::now();
        let err = run(slow, None, 0, Duration::from_millis(100)).unwrap_err();
        assert!(err.contains("longer than"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_run_that_writes_too_much_fails_without_keeping_it() {
        let mut loud = Command::new("sh");
        loud.args(["-c", "head -c 100000 /dev/zero"]);
        let started = Instant::now();
        let err = run(loud, None, 4096, Duration::from_secs(5)).unwrap_err();
        assert_eq!(err, "sh wrote more than 4096 bytes");
        assert!(started.elapsed() < Duration::from_secs(5));
        let mut quiet = Command::new("sh");
        quiet.args(["-c", "printf 1234"]);
        assert_eq!(
            run(quiet, None, 4, Duration::from_secs(5)).unwrap(),
            b"1234"
        );
    }

    #[test]
    fn a_file_that_cannot_run_is_not_a_tool() {
        let dir = std::env::temp_dir().join(format!("openloop-tools-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("ffmpeg");
        std::fs::write(&tool, "").unwrap();
        assert!(!executable(&tool));
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(executable(&tool));
        assert!(!executable(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
