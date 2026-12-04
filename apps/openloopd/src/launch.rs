//! How a library app is started and stopped: the command line, its log file, OpenLoop's runtime
//! manifest, and the signals (docs/ARCHITECTURE.md § App library).

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use openloop_control::{Launch, RegisteredApp};

/// Points every app started with `openloop_runtime` at this manifest instead of the one
/// `openloopd` finds.
pub const RUNTIME_JSON_VAR: &str = "OPENLOOP_RUNTIME_JSON";
/// A log bigger than this is started afresh at the next launch.
const MAX_LOG_BYTES: u64 = 8 << 20;
const MANIFEST_NAME: &str = "openloop_runtime.json";

/// The checkout `openloopd` was built from; `scripts/run.sh` writes the runtime's manifest into
/// its `build/`.
fn checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub struct Launcher {
    /// Where each app's stdout and stderr go, as `<id>.log`.
    pub logs: PathBuf,
    /// `RUNTIME_JSON_VAR`, when set.
    pub runtime: Option<PathBuf>,
    /// Where a manifest `openloopd` writes itself goes.
    pub manifest_dir: PathBuf,
    /// The Mach service apps reach this `openloopd` on, when it is not the default one.
    pub service: Option<String>,
}

impl Launcher {
    pub fn log_file(&self, id: &str) -> PathBuf {
        self.logs.join(format!("{id}.log"))
    }

    /// The command that starts `app`, with its output going to its log.
    pub fn command(&self, app: &RegisteredApp) -> Result<Command, String> {
        let mut command = match &app.launch {
            Launch::Bundle { path, args } => {
                let program = bundle_executable(path)?;
                let mut command = Command::new(program);
                // Where Finder starts an app.
                command.args(args).current_dir("/");
                command
            }
            Launch::Command {
                program,
                args,
                cwd,
                env,
            } => {
                if !program.is_file() {
                    return Err(format!("{} is not a file", program.display()));
                }
                let mut command = Command::new(program);
                command.args(args);
                match cwd.as_deref().or(program.parent()) {
                    Some(dir) => command.current_dir(dir),
                    None => command.current_dir("/"),
                };
                command.envs(env.iter().map(|(k, v)| (k, v)));
                command
            }
        };
        if app.openloop_runtime {
            command.env("XR_RUNTIME_JSON", self.runtime_manifest()?);
            if let Some(service) = &self.service {
                command.env(openloop_ipc::SERVICE_VAR, service);
            }
        }
        let log = self.open_log(&app.id).map_err(|e| {
            format!(
                "cannot open its log {}: {e}",
                self.log_file(&app.id).display()
            )
        })?;
        let err = log
            .try_clone()
            .map_err(|e| format!("cannot open its log: {e}"))?;
        command
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(err)
            // Its own process group, so a stop reaches whatever it starts as well.
            .process_group(0);
        Ok(command)
    }

    fn open_log(&self, id: &str) -> io::Result<fs::File> {
        fs::create_dir_all(&self.logs)?;
        let path = self.log_file(id);
        let fresh = fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES);
        let mut file = OpenOptions::new()
            .create(true)
            .append(!fresh)
            .write(true)
            .truncate(fresh)
            .open(path)?;
        writeln!(
            file,
            "--- {} openloopd starts {id}",
            crate::log::local_time()
        )?;
        Ok(file)
    }

    /// OpenLoop's runtime manifest: `RUNTIME_JSON_VAR`; else the one `scripts/run.sh` writes
    /// into the checkout's `build/`; else, on macOS, one written beside the app library for the
    /// runtime built in the checkout's target folder. The runtime is macOS-only: elsewhere its
    /// library is an empty crate the loader cannot negotiate with, so it is never picked.
    pub fn runtime_manifest(&self) -> Result<PathBuf, String> {
        if let Some(path) = &self.runtime {
            return if path.is_file() {
                Ok(path.clone())
            } else {
                Err(format!(
                    "{RUNTIME_JSON_VAR} names {}, which is not a file",
                    path.display()
                ))
            };
        }
        let checkout = checkout();
        let written = checkout.join("build").join(MANIFEST_NAME);
        if written.is_file() {
            return Ok(written);
        }
        if !cfg!(target_os = "macos") {
            return Err(format!(
                "no OpenLoop runtime to start it with: the runtime runs on macOS only, so set \
                 {RUNTIME_JSON_VAR} in openloopd's environment to one"
            ));
        }
        let target = option_env!("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| checkout.join("target"));
        let profiles = if cfg!(debug_assertions) {
            ["debug", "release"]
        } else {
            ["release", "debug"]
        };
        let library = profiles
            .iter()
            .map(|p| target.join(p).join("libopenloop_runtime.dylib"))
            .find(|p| p.is_file())
            .ok_or_else(|| {
                format!(
                    "no OpenLoop runtime to start it with: run scripts/run.sh once, or set \
                     {RUNTIME_JSON_VAR} in openloopd's environment"
                )
            })?;
        let library = library.canonicalize().unwrap_or(library);
        let manifest = serde_json::json!({
            "file_format_version": "1.0.0",
            "runtime": { "name": "OpenLoop", "library_path": library },
        });
        let path = self.manifest_dir.join(MANIFEST_NAME);
        let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            fs::create_dir_all(&self.manifest_dir)
                .and_then(|()| fs::write(&path, text))
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        Ok(path)
    }
}

/// A value of the bundle's Info.plist, read with `plutil`, which takes every plist format.
pub fn bundle_value(bundle: &Path, key: &str) -> Option<String> {
    let output = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(bundle.join("Contents/Info.plist"))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let value = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !value.is_empty()).then_some(value)
}

/// `Contents/MacOS/<CFBundleExecutable>`, else the executable named after the bundle.
pub fn bundle_executable(bundle: &Path) -> Result<PathBuf, String> {
    if !bundle.is_dir() {
        return Err(format!("{} is not an app bundle", bundle.display()));
    }
    let name = bundle_value(bundle, "CFBundleExecutable")
        .filter(|name| !name.contains('/'))
        .or_else(|| {
            bundle
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .ok_or_else(|| format!("{} names no executable", bundle.display()))?;
    let program = bundle.join("Contents/MacOS").join(name);
    if program.is_file() {
        Ok(program)
    } else {
        Err(format!("{} is not there", program.display()))
    }
}

/// Sends `signal` to the process group `pid` leads, else to `pid` alone if it has left it.
pub fn signal(pid: u32, signal: libc::c_int) {
    let pid = pid as libc::pid_t;
    // SAFETY: kill has no memory preconditions.
    if unsafe { libc::kill(-pid, signal) } != 0 {
        // SAFETY: as above.
        unsafe { libc::kill(pid, signal) };
    }
}

/// Blocks until child `pid` has exited, leaving it unreaped so its pid cannot be reused while
/// the caller still signals it.
pub fn wait_exited(pid: u32) -> io::Result<()> {
    loop {
        // SAFETY: siginfo_t is plain data that waitid fills.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer.
        let got = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if got == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// How a run ended, if not cleanly.
pub fn failure(status: ExitStatus) -> Option<String> {
    if status.success() {
        return None;
    }
    Some(match (status.code(), status.signal()) {
        (Some(code), _) => format!("exited with status {code}"),
        (None, Some(signal)) => format!("was ended by signal {signal} ({})", signal_name(signal)),
        _ => "ended".to_owned(),
    })
}

fn signal_name(signal: i32) -> &'static str {
    match signal {
        libc::SIGHUP => "SIGHUP",
        libc::SIGINT => "SIGINT",
        libc::SIGQUIT => "SIGQUIT",
        libc::SIGILL => "SIGILL",
        libc::SIGTRAP => "SIGTRAP",
        libc::SIGABRT => "SIGABRT",
        libc::SIGBUS => "SIGBUS",
        libc::SIGFPE => "SIGFPE",
        libc::SIGKILL => "SIGKILL",
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGPIPE => "SIGPIPE",
        libc::SIGTERM => "SIGTERM",
        _ => "signal",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn a_bundle_starts_from_the_executable_its_plist_names() {
        let dir = std::env::temp_dir().join(format!("olc-bundle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let bundle = dir.join("Thing.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(
            bundle.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>CFBundleExecutable</key><string>inner</string></dict></plist>"#,
        )
        .unwrap();
        assert!(bundle_executable(&bundle).is_err(), "named but missing");
        fs::write(bundle.join("Contents/MacOS/inner"), "").unwrap();
        assert_eq!(
            bundle_executable(&bundle).unwrap(),
            bundle.join("Contents/MacOS/inner")
        );
        assert!(bundle_executable(&dir.join("None.app")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_that_ends_badly_says_how() {
        assert_eq!(failure(ExitStatus::from_raw(0)), None);
        assert_eq!(
            failure(ExitStatus::from_raw(3 << 8)).as_deref(),
            Some("exited with status 3")
        );
        assert_eq!(
            failure(ExitStatus::from_raw(libc::SIGSEGV)).as_deref(),
            Some("was ended by signal 11 (SIGSEGV)")
        );
    }
}
