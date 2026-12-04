//! `openloopd apps ...` and `openloopd wifi ...`: the app library and Wi-Fi pairing from a shell
//! or a script, as a client of the running `openloopd`'s control API (docs/ARCHITECTURE.md § App
//! library, § Wi-Fi).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use openloop_control::{Launch, RegisteredApp, Request, Response, WifiStatus, call};

use crate::log;

/// Runs `openloopd apps <args>`.
pub fn run(args: impl Iterator<Item = String>, usage: &str) -> ExitCode {
    let request = match parse(args) {
        Ok(request) => request,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("openloopd apps: {e}");
            }
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    let listing = request == Request::Status;
    match call(&request) {
        Ok(Response::Status(status)) if listing => {
            print!("{}", table(&status.apps));
            ExitCode::SUCCESS
        }
        Ok(Response::Done { message }) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Ok(Response::Error { message }) => {
            eprintln!("openloopd apps: {message}");
            ExitCode::FAILURE
        }
        Ok(other) => {
            eprintln!("openloopd apps: an unexpected answer: {other:?}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!(
                "openloopd apps: cannot reach openloopd at {} ({e})",
                openloop_control::socket_path().display()
            );
            ExitCode::FAILURE
        }
    }
}

fn table(apps: &[openloop_control::AppEntry]) -> String {
    if apps.is_empty() {
        return "no apps registered\n".to_owned();
    }
    let mut out = String::new();
    for entry in apps {
        let state = match (entry.running, entry.pid, entry.in_front) {
            (true, Some(pid), true) => format!("running (pid {pid}), in the headset"),
            (true, Some(pid), false) => format!("running (pid {pid})"),
            (true, None, _) => "running".to_owned(),
            (false, ..) => "stopped".to_owned(),
        };
        let launch = match &entry.app.launch {
            Launch::Bundle { path, .. } => path.display().to_string(),
            Launch::Command { program, .. } => program.display().to_string(),
        };
        out.push_str(&format!(
            "{}\t{}\t{state}\t{launch}\n",
            entry.app.id, entry.app.name
        ));
        if let Some(error) = &entry.last_error {
            out.push_str(&format!("\tlast run: {error}\n"));
        }
    }
    out
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Request, String> {
    let verb = args.next().ok_or_else(String::new)?;
    let id = |args: &mut dyn Iterator<Item = String>| {
        let id = args.next().ok_or(format!("{verb} needs an app id"))?;
        match args.next() {
            Some(extra) => Err(format!("unexpected {extra:?}")),
            None => Ok(id),
        }
    };
    Ok(match verb.as_str() {
        "list" => match args.next() {
            Some(extra) => return Err(format!("unexpected {extra:?}")),
            None => Request::Status,
        },
        "remove" => Request::RemoveApp { id: id(&mut args)? },
        "launch" => Request::LaunchApp { id: id(&mut args)? },
        "stop" => Request::StopApp { id: id(&mut args)? },
        "register" => Request::RegisterApp {
            app: register(args)?,
        },
        "-h" | "--help" => return Err(String::new()),
        other => return Err(format!("unknown command {other:?}")),
    })
}

/// Runs `openloopd wifi <args>`.
pub fn wifi(mut args: impl Iterator<Item = String>, usage: &str) -> ExitCode {
    let request = match (args.next(), args.next(), args.next()) {
        (None, ..) => Request::WifiStatus,
        (Some(word), key, None) if word == "pair" => Request::WifiPair { key },
        (Some(word), Some(key), None) if word == "forget" => Request::WifiForget { key },
        _ => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    match call(&request) {
        Ok(Response::Wifi { status, message }) => {
            if !message.is_empty() {
                println!("{message}");
            }
            if request == Request::WifiStatus && status.on {
                print!("{}", wifi_table(&status, log::unix_ms()));
            }
            ExitCode::SUCCESS
        }
        Ok(Response::Error { message }) => {
            eprintln!("openloopd wifi: {message}");
            ExitCode::FAILURE
        }
        Ok(other) => {
            eprintln!("openloopd wifi: an unexpected answer: {other:?}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!(
                "openloopd wifi: cannot reach openloopd at {} ({e})",
                openloop_control::socket_path().display()
            );
            ExitCode::FAILURE
        }
    }
}

fn wifi_table(status: &WifiStatus, now_ms: u64) -> String {
    let short = |key: &str| key.get(..8).unwrap_or(key).to_owned();
    let mut out = format!(
        "This computer is {}\nWi-Fi on UDP port {}",
        status.key, status.port
    );
    if !status.addresses.is_empty() {
        out += &format!(" at {}", status.addresses.join(", "));
    }
    out.push('\n');
    if status.paired.is_empty() {
        out += "No headset is paired: link one up over USB once, or run `openloopd wifi pair`.\n";
    } else {
        out += "Paired:\n";
        for headset in &status.paired {
            // The headset chose its name: line breaks and escapes in it are shown, not obeyed.
            let name = if headset.name.is_empty() {
                "-".to_owned()
            } else {
                headset.name.escape_debug().to_string()
            };
            out += &format!(
                "  {}  {name}  paired {}\n",
                short(&headset.key),
                ago(now_ms, headset.at_ms)
            );
        }
    }
    if !status.refused.is_empty() {
        out += "Refused lately (`openloopd wifi pair KEY` pairs one):\n";
        for headset in &status.refused {
            out += &format!(
                "  {}  {}\n",
                short(&headset.key),
                ago(now_ms, headset.at_ms)
            );
        }
    }
    if let Some(until) = status.pairing_until_ms {
        out += &format!(
            "Pairing is open for {} s more: the next headset to connect is paired.\n",
            until.saturating_sub(now_ms) / 1000
        );
    }
    out
}

fn ago(now_ms: u64, at_ms: u64) -> String {
    let s = now_ms.saturating_sub(at_ms) / 1000;
    match s {
        0..60 => format!("{s} s ago"),
        60..3_600 => format!("{} min ago", s / 60),
        3_600..86_400 => format!("{} h ago", s / 3_600),
        _ => format!("{} days ago", s / 86_400),
    }
}

fn register(mut args: impl Iterator<Item = String>) -> Result<RegisteredApp, String> {
    let (mut id, mut name, mut icon) = (None, None, None);
    let (mut bundle, mut program, mut cwd) = (None, None, None);
    let mut env = Vec::new();
    let mut runtime = true;
    let mut rest = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--id" => id = Some(value()?),
            "--name" => name = Some(value()?),
            "--icon" => icon = Some(absolute(&value()?)?),
            "--no-openloop-runtime" => runtime = false,
            "--bundle" => bundle = Some(absolute(&value()?)?),
            "--command" => program = Some(find_program(&value()?)?),
            "--cwd" => cwd = Some(absolute(&value()?)?),
            "--env" => {
                let pair = value()?;
                let (key, value) = pair
                    .split_once('=')
                    .ok_or(format!("--env takes KEY=VALUE, not {pair:?}"))?;
                env.push((key.to_owned(), value.to_owned()));
            }
            "--" => {
                rest.extend(args.by_ref());
                break;
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    let launch = match (bundle, program) {
        (Some(path), None) if cwd.is_none() && env.is_empty() => {
            Launch::Bundle { path, args: rest }
        }
        (Some(_), None) => return Err("--cwd and --env go with --command".into()),
        (None, Some(program)) => Launch::Command {
            program,
            args: rest,
            cwd,
            env,
        },
        _ => return Err("give one of --bundle and --command".into()),
    };
    Ok(RegisteredApp {
        id: id.ok_or("--id is needed")?,
        name: name.ok_or("--name is needed")?,
        launch,
        icon,
        openloop_runtime: runtime,
    })
}

fn absolute(path: &str) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| format!("{path}: {e}"))
}

/// A program named without a folder is looked up on PATH, as a shell would.
fn find_program(program: &str) -> Result<PathBuf, String> {
    if program.contains('/') {
        return absolute(program);
    }
    std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .map(|dir| dir.join(program))
        .find(|path| is_executable(path))
        .ok_or(format!("no {program} on PATH"))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Request, String> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn a_command_is_registered_with_its_arguments() {
        let request = parsed(&[
            "register",
            "--id",
            "kenbu",
            "--name",
            "Kenbu",
            "--command",
            "/bin/sh",
            "--env",
            "A=b=c",
            "--",
            "--path",
            "/x",
        ])
        .unwrap();
        assert_eq!(
            request,
            Request::RegisterApp {
                app: RegisteredApp {
                    id: "kenbu".into(),
                    name: "Kenbu".into(),
                    launch: Launch::Command {
                        program: "/bin/sh".into(),
                        args: vec!["--path".into(), "/x".into()],
                        cwd: None,
                        env: vec![("A".into(), "b=c".into())],
                    },
                    icon: None,
                    openloop_runtime: true,
                }
            }
        );
        let Ok(Request::RegisterApp { app }) = parsed(&[
            "register",
            "--id",
            "sh",
            "--name",
            "Sh",
            "--command",
            "sh",
            "--no-openloop-runtime",
        ]) else {
            panic!("a program on PATH");
        };
        assert!(!app.openloop_runtime);
        assert!(matches!(app.launch, Launch::Command { program, .. } if program.is_absolute()));
    }

    #[test]
    fn a_registration_needs_one_way_to_start() {
        let base = ["register", "--id", "x", "--name", "X"];
        assert!(parsed(&base).is_err());
        let both = [&base[..], &["--bundle", "/A.app", "--command", "/bin/sh"]].concat();
        assert!(parsed(&both).is_err());
        let bundle_env = [&base[..], &["--bundle", "/A.app", "--env", "A=1"]].concat();
        assert!(parsed(&bundle_env).is_err());
        let bundle = [&base[..], &["--bundle", "/A.app", "--", "-x"]].concat();
        assert!(matches!(
            parsed(&bundle),
            Ok(Request::RegisterApp { app }) if app.launch == Launch::Bundle { path: "/A.app".into(), args: vec!["-x".into()] }
        ));
    }

    #[test]
    fn a_headset_name_cannot_write_its_own_lines() {
        let status = WifiStatus {
            on: true,
            paired: vec![openloop_control::WifiHeadset {
                key: "ab".repeat(32),
                name: "Quest\nPaired:\n  ffffffff  \x1b[2Jme".into(),
                at_ms: 0,
            }],
            ..WifiStatus::default()
        };
        let table = wifi_table(&status, 0);
        assert_eq!(
            table.lines().filter(|l| l.starts_with("Paired")).count(),
            1,
            "{table}"
        );
        assert!(
            !table.lines().any(|l| l.starts_with("  ffffffff")),
            "{table}"
        );
        assert!(!table.contains('\x1b'), "{table}");
        assert!(table.contains(r"Quest\nPaired:\n"), "{table}");
    }

    #[test]
    fn the_other_commands_take_one_id() {
        assert_eq!(parsed(&["list"]).unwrap(), Request::Status);
        assert_eq!(
            parsed(&["launch", "kenbu"]).unwrap(),
            Request::LaunchApp { id: "kenbu".into() }
        );
        assert!(parsed(&["stop"]).is_err());
        assert!(parsed(&["remove", "a", "b"]).is_err());
        assert!(parsed(&["dance"]).is_err());
        assert!(parsed(&[]).is_err());
    }
}
