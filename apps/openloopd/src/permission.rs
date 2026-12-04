//! `openloopd audio-permission` and `openloopd audio-check`: the one-shot runs a person makes at the
//! Mac (docs/ARCHITECTURE.md § Audio). macOS only: Linux asks no permission to capture audio. They run openloopd's own binary, as a launchd job, because
//! TCC was seen keying a bare binary's grants on its path and code requirement, and holds a
//! process started from a shell to the shell's app. `scripts/openloopd.sh audio-permission`
//! and `audio-check` start them, and so does [`submit`], for the control API, the same way.
//! Either one that receives audio writes the grant file the agent waits for before it taps any
//! app.

#[cfg(target_os = "macos")]
use std::fs;
#[cfg(target_os = "macos")]
use std::io::{self, Read};
#[cfg(target_os = "macos")]
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;
#[cfg(target_os = "macos")]
use std::process::{Command, Output, Stdio};
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use std::thread;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use openloop_audiotap::probe::{Outcome, ProbeOptions, live_check, request_permission};

#[cfg(target_os = "macos")]
use crate::audio::Permission;
#[cfg(target_os = "macos")]
use crate::log::local_time;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Permission,
    Check,
}

impl Mode {
    pub fn parse(text: &str) -> Option<Mode> {
        match text {
            "audio-permission" => Some(Mode::Permission),
            "audio-check" => Some(Mode::Check),
            _ => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Mode::Permission => "permission",
            Mode::Check => "check",
        }
    }

    /// How long a run may take: the permission prompt waits for a person.
    #[cfg(target_os = "macos")]
    fn limit(self) -> Duration {
        match self {
            Mode::Permission => Duration::from_secs(300),
            Mode::Check => Duration::from_secs(120),
        }
    }
}

/// What the control API's audio requests run: the binary launchd runs as `openloopd`, under its
/// label.
#[derive(Clone, Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Jobs {
    pub binary: PathBuf,
    /// openloopd's own launchd label; a run is `<label>.audio-<mode>`.
    pub label: String,
    /// The grant and block files' directory.
    pub state: PathBuf,
    /// Where each run's plist and output go, a directory per run.
    pub logs: PathBuf,
}

/// One run at a time, from the control API.
#[cfg(target_os = "macos")]
static RUNNING: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
const LAUNCHCTL: &str = "/bin/launchctl";

/// Counts UserNotificationCenter's windows, which is what a pending permission prompt is.
#[cfg(target_os = "macos")]
const ALERTS: &str = r#"
ObjC.import("CoreGraphics");
const windows = ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1, 0));
let alerts = 0;
for (let i = 0; i < windows.count; i++) {
  if (ObjC.unwrap(windows.objectAtIndex(i).objectForKey("kCGWindowOwnerName")) === "UserNotificationCenter") alerts++;
}
alerts;"#;

/// Runs `openloopd audio-<mode>` once as a launchd job, as `scripts/openloopd.sh audio-<mode>`
/// does, with the same refusals: a recorded block, a run still loaded, or a system alert on
/// screen that may be a pending prompt (a tap operation issued while one was pending once wedged
/// coreaudiod for hours). Nothing retries. A run still going at its limit is ended with SIGTERM,
/// whose default action issues no further HAL call, and leaves the block file.
#[cfg(target_os = "macos")]
pub fn submit(jobs: &Jobs, mode: Mode) -> Result<String, String> {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err("an audio-permission or audio-check run is already going".into());
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Release);
        }
    }
    let _done = Done;
    let script = format!("scripts/openloopd.sh audio-{}", mode.word());
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    if uid == 0 {
        return Err("openloopd runs as root; run it as yourself".into());
    }
    let domain = format!("gui/{uid}");
    let permission = Permission::in_dir(jobs.state.clone());
    if let Some(reason) = permission.blocked_reason() {
        return Err(format!(
            "refused: an earlier capture recorded a block ({reason}). Answer any System Audio              Recording prompt on screen, check System Settings > Privacy & Security > Screen &              System Audio Recording, then run `{script} --prompt-answered` at the Mac"
        ));
    }
    for other in ["audio-permission", "audio-check"] {
        let other = format!("{}.{other}", jobs.label);
        if print(&domain, &other).is_some() {
            return Err(format!("refused: {other} is still loaded"));
        }
    }
    let alerts = run_to_end(
        Command::new("/usr/bin/osascript").args(["-l", "JavaScript", "-e", ALERTS]),
        Duration::from_secs(10),
    )
    .ok()
    .filter(|out| out.status.success())
    .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned());
    if alerts.as_deref() != Some("0") {
        return Err(format!(
            "refused: a system alert is on screen (UserNotificationCenter: {}) and may be a              pending permission prompt. Answer it first, or, if it is unrelated, run `{script}              --ignore-alerts` at the Mac",
            alerts.as_deref().unwrap_or("unknown")
        ));
    }

    let job = format!("{}.audio-{}", jobs.label, mode.word());
    let run_dir = jobs
        .logs
        .join(format!("{}-{}", mode.word(), crate::log::file_stamp()));
    fs::create_dir_all(&run_dir)
        .map_err(|e| format!("cannot create {}: {e}", run_dir.display()))?;
    let plist = run_dir.join(format!("{job}.plist"));
    fs::write(&plist, job_plist(&job, jobs, &run_dir))
        .map_err(|e| format!("cannot write {}: {e}", plist.display()))?;
    let stdout = run_dir.join("stdout.log");
    let _ = fs::write(&stdout, "");

    let bootstrapped = run_to_end(
        Command::new(LAUNCHCTL)
            .arg("bootstrap")
            .arg(&domain)
            .arg(&plist),
        Duration::from_secs(10),
    )
    .map_err(|e| format!("launchctl bootstrap: {e}"))?;
    if !bootstrapped.status.success() {
        let _ = fs::remove_file(&plist);
        return Err(format!(
            "launchctl bootstrap {domain} {}: {}",
            plist.display(),
            String::from_utf8_lossy(&bootstrapped.stderr).trim()
        ));
    }
    let target = format!("{domain}/{job}");
    let finished = wait_until_done(&domain, &job, mode.limit());
    if !finished {
        // Still inside a HAL call this long is what a pending prompt looks like.
        if !permission.blocked.exists() {
            let _ = fs::write(
                &permission.blocked,
                format!(
                    "openloopd terminated an audio-{} run still inside a Core Audio call after                      {}s; a prompt may be pending\n",
                    mode.word(),
                    mode.limit().as_secs()
                ),
            );
        }
        let _ = launchctl(&["kill", "SIGTERM", &target]);
        if !wait_until_done(&domain, &job, Duration::from_secs(10)) {
            let _ = launchctl(&["kill", "SIGKILL", &target]);
        }
    }
    let code = print(&domain, &job)
        .and_then(|text| field(&text, "last exit code").and_then(|c| c.parse::<i32>().ok()))
        .unwrap_or(1);
    thread::sleep(Duration::from_millis(200));
    let _ = launchctl(&["bootout", &target]);
    let _ = fs::remove_file(&plist);

    let outcome: Vec<String> = fs::read_to_string(&stdout)
        .unwrap_or_default()
        .lines()
        .skip_while(|line| !line.starts_with("OUTCOME"))
        .map(str::to_owned)
        .collect();
    let outcome = if outcome.is_empty() {
        String::new()
    } else {
        format!("{}; ", outcome.join(" "))
    };
    let logs = run_dir.display();
    match (code, mode) {
        (0, Mode::Permission) => Ok(format!(
            "granted: openloopd now plays the app in front in the headset ({outcome}logs in              {logs})"
        )),
        (0, Mode::Check) => Ok(format!("passed ({outcome}logs in {logs})")),
        (2, _) => Err(format!(
            "blocked: nothing touches Core Audio until a person acts ({outcome}logs in {logs}).              Answer any prompt on screen, check System Settings > Privacy & Security > Screen &              System Audio Recording, then run `{script} --prompt-answered` at the Mac"
        )),
        _ if !finished => Err(format!(
            "still running after {}s, so it was ended; a prompt may be pending ({outcome}logs              in {logs})",
            mode.limit().as_secs()
        )),
        (code, _) => Err(format!(
            "failed with exit code {code} ({outcome}logs in {logs})"
        )),
    }
}

#[cfg(target_os = "macos")]
fn job_plist(job: &str, jobs: &Jobs, run_dir: &Path) -> String {
    let string = |text: &str| format!("<string>{}</string>", xml_escape(text));
    let path = |path: &Path| string(&path.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>{label}
  <key>ProgramArguments</key>
  <array>
    {binary}
    {mode}
    <string>--out</string>{out}
    <string>--audio-state</string>{state}
  </array>
  <key>WorkingDirectory</key>{out}
  <key>StandardOutPath</key>{stdout}
  <key>StandardErrorPath</key>{stderr}
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><false/>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#,
        label = string(job),
        binary = path(&jobs.binary),
        mode = string(job.rsplit('.').next().unwrap_or_default()),
        out = path(run_dir),
        state = path(&jobs.state),
        stdout = path(&run_dir.join("stdout.log")),
        stderr = path(&run_dir.join("stderr.log")),
    )
}

#[cfg(target_os = "macos")]
fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Whether the job has run and stopped, waiting up to `limit`.
#[cfg(target_os = "macos")]
fn wait_until_done(domain: &str, job: &str, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(text) = print(domain, job) {
            let runs = field(&text, "runs").and_then(|r| r.parse::<u32>().ok());
            if runs.unwrap_or(0) >= 1 && field(&text, "state") == Some("not running") {
                return true;
            }
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

/// `launchctl print <domain>/<job>`, if it is loaded.
#[cfg(target_os = "macos")]
fn print(domain: &str, job: &str) -> Option<String> {
    let out = launchctl(&["print", &format!("{domain}/{job}")]).ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A top-level `key = value` line of `launchctl print`.
#[cfg(target_os = "macos")]
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        line.strip_prefix('\t')?
            .strip_prefix(key)?
            .strip_prefix(" = ")
            .map(str::trim)
    })
}

#[cfg(target_os = "macos")]
fn launchctl(args: &[&str]) -> io::Result<Output> {
    run_to_end(Command::new(LAUNCHCTL).args(args), Duration::from_secs(10))
}

/// Runs `command` to the end, killing it at `timeout`.
#[cfg(target_os = "macos")]
fn run_to_end(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
            if let Some(mut out) = child.stdout.take() {
                out.read_to_end(&mut stdout)?;
            }
            if let Some(mut err) = child.stderr.take() {
                err.read_to_end(&mut stderr)?;
            }
            return Ok(Output {
                status,
                stdout,
                stderr,
            });
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Exit status: 0 passed, 1 failed, 2 capture blocked, 3 not a launchd job, 64 bad arguments.
#[cfg(target_os = "macos")]
pub fn run(mode: Mode, mut args: impl Iterator<Item = String>, usage: &str) -> ExitCode {
    let (mut out_dir, mut state) = (None, Permission::default_dir());
    while let Some(flag) = args.next() {
        match (flag.as_str(), args.next()) {
            ("--out", Some(dir)) => out_dir = Some(PathBuf::from(dir)),
            ("--audio-state", Some(dir)) => state = PathBuf::from(dir),
            _ => {
                eprintln!("{usage}");
                return ExitCode::from(64);
            }
        }
    }
    let Some(out_dir) = out_dir else {
        eprintln!("{usage}");
        return ExitCode::from(64);
    };
    // SAFETY: getppid has no preconditions.
    if unsafe { libc::getppid() } != 1 {
        eprintln!(
            "refusing to run: start this through scripts/openloopd.sh audio-permission or \
             audio-check, as a launchd job, or the prompt and the grant go to this terminal"
        );
        return ExitCode::from(3);
    }
    for dir in [&out_dir, &state] {
        if let Err(e) = fs::create_dir_all(dir) {
            eprintln!("cannot create {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
    }
    let permission = Permission::in_dir(state);
    let options = ProbeOptions {
        out_dir,
        marker: Some(permission.blocked.clone()),
    };
    let result = match mode {
        Mode::Permission => request_permission(&options),
        Mode::Check => live_check(&options),
    };
    if openloop_audiotap::permission_proven() {
        let binary = std::env::current_exe().unwrap_or_default();
        let note = format!("{} audio arrived in {}\n", local_time(), binary.display());
        if let Err(e) = fs::write(&permission.granted, note) {
            eprintln!("cannot write {}: {e}", permission.granted.display());
        }
    }
    match result {
        Ok(Outcome::Passed) => {
            println!("OUTCOME passed");
            ExitCode::SUCCESS
        }
        Ok(Outcome::Blocked(reason)) => {
            println!("OUTCOME blocked: {reason}");
            ExitCode::from(2)
        }
        Ok(Outcome::Failed(problems)) => {
            println!("OUTCOME failed");
            for problem in problems {
                println!("  - {problem}");
            }
            ExitCode::FAILURE
        }
        Err(e) => {
            println!("OUTCOME error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What the control API answers on Linux, where no run applies, whether or not `openloopd` is
/// a service.
#[cfg(not(target_os = "macos"))]
pub fn unsupported(mode: Mode) -> String {
    format!(
        "audio-{} is macOS's: Linux asks no permission to capture audio",
        mode.word()
    )
}

#[cfg(not(target_os = "macos"))]
pub fn run(mode: Mode, _args: impl Iterator<Item = String>, _usage: &str) -> ExitCode {
    eprintln!(
        "openloopd audio-{}: macOS only; Linux asks no permission to capture audio",
        mode.word()
    );
    ExitCode::from(2)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn launchctl_print_fields_are_read_at_the_top_level_only() {
        let text = "gui/501/dev.openloop.openloopd.audio-check = {\n\tactive count = 0\n\t\
                    state = not running\n\truns = 1\n\tlast exit code = 2\n\tenvironment = \
                    {\n\t\tstate = nested\n\t}\n}\n";
        assert_eq!(field(text, "state"), Some("not running"));
        assert_eq!(field(text, "runs"), Some("1"));
        assert_eq!(field(text, "last exit code"), Some("2"));
        assert_eq!(field(text, "pid"), None);
    }

    #[test]
    fn a_job_plist_names_the_mode_and_escapes_paths() {
        let jobs = Jobs {
            binary: "/a/openloopd".into(),
            label: "dev.openloop.openloopd".into(),
            state: "/a&b".into(),
            logs: "/logs".into(),
        };
        let plist = job_plist(
            "dev.openloop.openloopd.audio-check",
            &jobs,
            Path::new("/logs/check-1"),
        );
        assert!(plist.contains("<string>audio-check</string>"), "{plist}");
        assert!(plist.contains("<string>/a&amp;b</string>"), "{plist}");
        assert!(plist.contains("<key>KeepAlive</key><false/>"));
    }
}
