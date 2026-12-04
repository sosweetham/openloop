//! What a running process is, read from the kernel by pid: its executable, its arguments and its
//! working folder (libproc and sysctl on macOS, `/proc` on Linux). The control API turns an app's
//! OpenXR session into a library registration with it (`Request::DraftApp`), and tells which
//! registered app a session is a run of.

#[cfg(target_os = "macos")]
use std::ffi::{CStr, OsStr};
#[cfg(target_os = "macos")]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use openloop_control::{Launch, RegisteredApp, valid_app_id};

use crate::launch::bundle_executable;

/// The process's executable, symlinks resolved.
#[cfg(target_os = "linux")]
pub fn executable(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// The process's arguments, its own name first.
#[cfg(target_os = "linux")]
pub fn arguments(pid: u32) -> Option<Vec<String>> {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .ok()
        .map(|bytes| parse_cmdline(&bytes))
}

/// `/proc/PID/cmdline`: each argument NUL-terminated.
#[cfg(target_os = "linux")]
fn parse_cmdline(bytes: &[u8]) -> Vec<String> {
    bytes
        .strip_suffix(&[0])
        .unwrap_or(bytes)
        .split(|&b| b == 0)
        .filter(|_| !bytes.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

/// The process's working folder.
#[cfg(target_os = "linux")]
pub fn working_folder(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// The process's executable, symlinks resolved (proc_pidpath).
#[cfg(target_os = "macos")]
pub fn executable(pid: u32) -> Option<PathBuf> {
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as large as the call is told it is.
    let len = unsafe {
        libc::proc_pidpath(
            pid as libc::c_int,
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
        )
    };
    (len > 0).then(|| PathBuf::from(OsStr::from_bytes(&buffer[..len as usize])))
}

/// The process's arguments, its own name first (sysctl KERN_PROCARGS2: argc, the executable
/// path, padding NULs, then argc NUL-terminated arguments).
#[cfg(target_os = "macos")]
pub fn arguments(pid: u32) -> Option<Vec<String>> {
    let mut max: libc::c_int = 0;
    let mut size = size_of::<libc::c_int>();
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    // SAFETY: `max` is the c_int the call writes, `size` its size.
    let ok = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            2,
            (&mut max as *mut libc::c_int).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } == 0;
    if !ok || max <= 0 {
        return None;
    }
    let mut buffer = vec![0u8; max as usize];
    let mut size = buffer.len();
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    // SAFETY: the buffer is `size` bytes, which the call is told and updates.
    let ok = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } == 0;
    if !ok {
        return None;
    }
    parse_procargs(&buffer[..size])
}

#[cfg(target_os = "macos")]
fn parse_procargs(bytes: &[u8]) -> Option<Vec<String>> {
    let argc = i32::from_ne_bytes(bytes.get(..4)?.try_into().ok()?);
    let mut rest = &bytes[4..];
    // The executable path, then NUL padding.
    let end = rest.iter().position(|&b| b == 0)?;
    rest = &rest[end..];
    let start = rest.iter().position(|&b| b != 0)?;
    rest = &rest[start..];
    let mut out = Vec::with_capacity(argc.max(0) as usize);
    for _ in 0..argc.max(0) {
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        out.push(String::from_utf8_lossy(&rest[..end]).into_owned());
        rest = rest.get(end + 1..).unwrap_or(&[]);
    }
    Some(out)
}

/// The process's working folder (proc_pidinfo PROC_PIDVNODEPATHINFO).
#[cfg(target_os = "macos")]
pub fn working_folder(pid: u32) -> Option<PathBuf> {
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    // SAFETY: `info` is the struct this flavour fills, `size` its size.
    let read = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&mut info as *mut libc::proc_vnodepathinfo).cast(),
            size,
        )
    };
    if read != size {
        return None;
    }
    // SAFETY: the kernel NUL-terminates vip_path within its buffer.
    let path = unsafe { CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast()) };
    let path = PathBuf::from(OsStr::from_bytes(path.to_bytes()));
    (!path.as_os_str().is_empty()).then_some(path)
}

/// The bundle an executable is the main program of (`Foo.app/Contents/MacOS/foo` → `Foo.app`).
pub fn bundle_of(executable: &Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension().is_some_and(|e| e == "app");
    is_bundle.then(|| bundle.to_path_buf())
}

/// A registration for the running process `pid`, named `name` (what the app told OpenXR, or
/// empty), with an id none of `taken` has.
pub fn draft(pid: u32, name: &str, taken: &[String]) -> Result<RegisteredApp, String> {
    let executable =
        executable(pid).ok_or_else(|| format!("Process {pid} is gone or cannot be read."))?;
    let args: Vec<String> = arguments(pid)
        .unwrap_or_default()
        .into_iter()
        .skip(1)
        .collect();
    let (launch, fallback) = match bundle_of(&executable) {
        Some(bundle) => {
            let stem = file_stem(&bundle);
            (Launch::Bundle { path: bundle, args }, stem)
        }
        None => {
            let cwd = working_folder(pid).filter(|dir| dir != Path::new("/"));
            let stem = file_stem(&executable);
            let launch = Launch::Command {
                program: executable,
                args,
                cwd,
                env: Vec::new(),
            };
            (launch, stem)
        }
    };
    let name = if name.trim().is_empty() {
        fallback
    } else {
        name.trim().to_owned()
    };
    Ok(RegisteredApp {
        id: unique_id(&slug(&name), taken),
        name,
        launch,
        icon: None,
        openloop_runtime: true,
    })
}

/// Whether the process whose executable is `running` is a run of `app`.
pub fn runs(app: &RegisteredApp, running: &Path) -> bool {
    let program = match &app.launch {
        Launch::Command { program, .. } => program.clone(),
        Launch::Bundle { path, .. } => match bundle_executable(path) {
            Ok(program) => program,
            Err(_) => return false,
        },
    };
    std::fs::canonicalize(&program).is_ok_and(|program| program == running)
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "app".to_owned())
}

/// `name` as an id: lowercase letters and digits, other runs of characters one dash.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(56).collect();
    if valid_app_id(&out) {
        out
    } else {
        "app".to_owned()
    }
}

fn unique_id(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken.iter().any(|t| t == id))
        .expect("an unused number exists")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn cmdline_gives_each_argument() {
        assert_eq!(
            parse_cmdline(b"godot\0--path\0/x y\0"),
            ["godot", "--path", "/x y"].map(String::from)
        );
        assert_eq!(parse_cmdline(b"a\0\0b\0"), ["a", "", "b"].map(String::from));
        assert!(parse_cmdline(b"").is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn procargs_give_the_arguments_after_the_executable_and_its_padding() {
        let mut bytes = 3i32.to_ne_bytes().to_vec();
        bytes.extend_from_slice(b"/usr/bin/godot\0\0\0\0godot\0--path\0/x y\0SHELL=/bin/zsh\0");
        assert_eq!(
            parse_procargs(&bytes).unwrap(),
            ["godot", "--path", "/x y"].map(String::from)
        );
    }

    #[test]
    fn a_bundles_main_program_names_its_bundle() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Godot.app/Contents/MacOS/Godot")),
            Some(PathBuf::from("/Applications/Godot.app"))
        );
        assert_eq!(bundle_of(Path::new("/opt/homebrew/bin/godot")), None);
        assert_eq!(bundle_of(Path::new("/x/Contents/MacOS/y")), None);
    }

    #[test]
    fn ids_come_from_the_name_and_never_clash() {
        assert_eq!(slug("Kenbu"), "kenbu");
        assert_eq!(slug("  My Game (Godot) "), "my-game-godot");
        assert_eq!(slug("初音"), "app");
        let taken = vec!["kenbu".to_owned(), "kenbu-2".to_owned()];
        assert_eq!(unique_id("kenbu", &taken), "kenbu-3");
        assert_eq!(unique_id("hello", &taken), "hello");
    }

    #[test]
    fn this_test_process_drafts_as_a_command_with_its_own_arguments() {
        let pid = std::process::id();
        let app = draft(pid, "", &[]).unwrap();
        let Launch::Command { program, .. } = &app.launch else {
            panic!("a test binary is no bundle: {:?}", app.launch);
        };
        assert_eq!(Some(program.clone()), executable(pid));
        assert!(valid_app_id(&app.id), "{}", app.id);
        assert!(runs(&app, &std::fs::canonicalize(program).unwrap()));
        assert_eq!(working_folder(pid), std::env::current_dir().ok());
    }
}
