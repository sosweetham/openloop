//! `openloopd`: the per-user launchd agent that owns the headset. Every OpenXR app's runtime
//! reaches it over NSXPC and a shared-memory region (docs/ARCHITECTURE.md § Runtime ↔ openloopd);
//! `scripts/openloopd.sh` builds, signs and installs it.

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod adb;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod audio;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod cli;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod control;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod convert;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod daemon;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod icon;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod launch;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod library;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod log;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod media;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod ncm;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod permission;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod process;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod report;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod session;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod stage;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod telemetry;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod usb;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod wifi;

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() -> std::process::ExitCode {
    agent::main()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn main() {}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod agent {
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::thread;
    use std::time::Duration;

    use openloop_control::{AudioSource, Settings};
    use openloop_ipc::control::Listener;
    use openloop_protocol::USB_PORT;
    use openloop_stream::link::{USB_PORT_VAR, usb_port};
    use openloop_stream::{Headset, NcmTransport, UsbTransport};

    use crate::adb::{self, Keeper, Seen};
    use crate::audio::{self, Audio, Permission};
    use crate::control::{self, Control, Live, Server};
    use crate::daemon::{Daemon, Hub};
    use crate::launch::{self as launcher, Launcher};
    use crate::library::Library;
    use crate::log;
    use crate::media;
    use crate::ncm::QuestInterfaces;
    use crate::permission::{self, Jobs};
    use crate::stage::Stage;
    use crate::telemetry::{self, Telemetry};
    use crate::wifi::Wifi;

    const USAGE: &str = "\
usage: openloopd [--service NAME] [--usb-port PORT] [--no-adb] [--no-ncm]
               [--ncm-interface NAME] [--no-wifi] [--wifi-port PORT] [--reports DIR]
               [--audio tap|synthetic|off] [--play-on-mac] [--audio-state DIR]
               [--app-logs DIR]
       openloopd wifi [pair [KEY] | forget KEY]
       openloopd audio-permission|audio-check --out DIR [--audio-state DIR]
       openloopd apps list
       openloopd apps register --id ID --name NAME [--icon PATH] [--no-openloop-runtime]
                 (--bundle PATH | --command PROGRAM [--cwd DIR] [--env KEY=VALUE]...)
                 [-- ARGS...]
       openloopd apps remove|launch|stop ID

Owns the headset for every OpenXR app on this computer. On macOS launchd runs it from
~/Library/LaunchAgents/dev.openloop.openloopd.plist, on Linux systemd from the user unit
~/.config/systemd/user/openloopd.service; scripts/openloopd.sh install sets either up.

STATE below is ~/Library/Application Support/OpenLoop on macOS and $XDG_STATE_HOME/openloop
(else ~/.local/state/openloop) on Linux; LOGS is ~/Library/Logs/OpenLoop on macOS and STATE/logs
on Linux.

It starts from the settings the OpenLoop app saves (OPENLOOP_SETTINGS, else STATE/settings.json);
the environment variables below and then the flags override them for this run. The app reaches
it on the control socket (OPENLOOP_CONTROL_SOCKET, else control.sock beside the settings).

  --service NAME     the service runtimes reach it as (default dev.openloop.openloopd): on macOS
                     a Mach service, one of the launchd plist's MachServices; on Linux the name of
                     its socket in $XDG_RUNTIME_DIR/openloop, or the socket's path
  --usb-port PORT    the port the headset connects to, on loopback through its adb reverse
                     tunnel and on its USB network (default OPENLOOP_USB_PORT, else the saved
                     usb_port, 47800 unless changed); 0 picks a free one
  --no-adb           leave adb alone; on any port but 47800 it is left alone anyway, so a test
                     instance never takes the real headset's tunnel
  --no-ncm           do not listen on the headset's USB network (also OPENLOOP_NCM=off); on any
                     port but 47800 it is not listened on anyway, unless --ncm-interface is given
  --ncm-interface NAME
                     USB networking listens on the Quest's own USB network interface;
                     --ncm-interface listens on NAME instead and skips the Quest check, for tests
                     (lo0) or a Quest the check misses. The headset protocol has no
                     authentication, so anything on NAME's link can then take the headset's
                     place: never name a shared network such as Wi-Fi
  --no-wifi          do not serve headsets over Wi-Fi (also OPENLOOP_WIFI=off); on any USB port
                     but 47800 it is off anyway, unless --wifi-port is given
  --wifi-port PORT   the UDP port paired headsets reach it on over Wi-Fi (default the saved
                     wifi_port, 47801 unless changed; any free one if it is taken); 0 picks a
                     free one. Only the instance on USB port 47800 advertises itself over mDNS
                     and listens beyond loopback
  --reports DIR      where session reports go (default LOGS/sessions)
  --audio SOURCE     the app's sound in the headset (default OPENLOOP_AUDIO, else the saved
                     audio, tap unless changed): tap captures the app in front with Core Audio
                     once audio-permission has passed, on macOS only so far; synthetic sends a
                     test tone instead; off leaves sound on the computer
  --play-on-mac      with tap, the app is heard on the Mac as well as in the headset
  --audio-state DIR  where the permission's grant and block files live (default STATE)
  --app-logs DIR     where each library app's output goes, as ID.log (default LOGS/apps)
  --gpu NAME         on Linux, the GPU that converts movies: a render node (/dev/dri/renderD129)
                     or its maker (intel, amd, nvidia); default the saved gpu, else the first that
                     keeps HDR, else the first that encodes H.264. One that cannot convert is
                     passed over

wifi shows this computer's Wi-Fi key and the headsets paired with it, and those refused lately
(OPENLOOP_WIFI_STATE, else STATE, keeps the key and the list). A headset is paired as it links up
over USB, or with pair: by the start of its key, as wifi lists it, or with no KEY the one headset
refused in the last ten minutes, or else the next to connect within two minutes. forget unpairs
one and cuts its link.

audio-permission asks once for macOS's System Audio Recording permission by tapping a silent
afplay; audio-check captures a known tone and measures it. Both run only as a one-shot launchd
job (scripts/openloopd.sh audio-permission | audio-check), so the grant is openloopd's own.
Linux asks no such permission.

apps talks to the running openloopd's app library (OPENLOOP_APPS, else apps.json beside the
settings): the apps the headset lists and can start on this computer. register adds an app or
replaces the one with its ID; --bundle starts a .app's executable, --command a program (a bare
name is looked up on PATH) in --cwd, else the program's folder; ARGS are passed to either. Each
app gets OpenLoop as its OpenXR runtime (the manifest OPENLOOP_RUNTIME_JSON names, else this
checkout's)
unless --no-openloop-runtime. --icon takes a PNG, JPEG or ICNS; a bundle's own icon is used
otherwise. remove refuses a running app; stop sends SIGTERM, then SIGKILL after 5 s.";

    /// Overrides the default `--audio` source, as a launchd plist's environment can.
    const AUDIO_VAR: &str = "OPENLOOP_AUDIO";
    /// `off` turns USB networking off, as `--no-ncm` does.
    const NCM_VAR: &str = "OPENLOOP_NCM";
    /// `off` turns Wi-Fi off, as `--no-wifi` does.
    const WIFI_VAR: &str = "OPENLOOP_WIFI";

    /// What `parse` reads from the environment.
    struct Environment {
        audio: Option<String>,
        /// `None` when unset.
        port: Result<Option<u16>, String>,
        ncm: Option<String>,
        wifi: Option<String>,
    }

    impl Environment {
        fn current() -> Self {
            let var = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
            Self {
                audio: var(AUDIO_VAR),
                port: match var(USB_PORT_VAR) {
                    Some(_) => usb_port().map(Some).map_err(|e| e.to_string()),
                    None => Ok(None),
                },
                ncm: var(NCM_VAR),
                wifi: var(WIFI_VAR),
            }
        }
    }

    struct Options {
        service: String,
        port: u16,
        adb: bool,
        ncm: bool,
        ncm_interface: Option<String>,
        wifi: bool,
        wifi_port: u16,
        reports: PathBuf,
        audio: audio::Source,
        play_on_mac: bool,
        audio_state: PathBuf,
        app_logs: PathBuf,
        telemetry_cache_mb: u32,
        gpu: Option<String>,
    }

    impl Options {
        /// What this run uses, as the control API shows it.
        fn settings(&self) -> Settings {
            Settings {
                audio: control::source(self.audio),
                play_on_mac: self.play_on_mac,
                adb: self.adb,
                usb_network: self.ncm,
                usb_port: self.port,
                ncm_interface: self.ncm_interface.clone(),
                telemetry_cache_mb: self.telemetry_cache_mb,
                wifi: self.wifi,
                wifi_port: self.wifi_port,
                gpu: self.gpu.clone(),
            }
        }
    }

    fn audio_source(text: &str) -> Result<audio::Source, String> {
        audio::Source::parse(text).ok_or(format!(
            "the audio source is tap, synthetic or off, not {text:?}"
        ))
    }

    /// The saved settings, then the environment, then the flags: each wins over the one before.
    fn parse(
        mut args: impl Iterator<Item = String>,
        env: &Environment,
        saved: &Settings,
    ) -> Result<Options, String> {
        let audio = match &env.audio {
            Some(text) => audio_source(text).map_err(|e| format!("{AUDIO_VAR}: {e}"))?,
            None => match saved.audio {
                AudioSource::Tap => audio::Source::Tap,
                AudioSource::Synthetic => audio::Source::Synthetic,
                AudioSource::Off => audio::Source::Off,
            },
        };
        let ncm = match env.ncm.as_deref() {
            None => saved.usb_network,
            Some("on") => true,
            Some("off") => false,
            Some(other) => return Err(format!("{NCM_VAR} is on or off, not {other:?}")),
        };
        let wifi = match env.wifi.as_deref() {
            None => saved.wifi,
            Some("on") => true,
            Some("off") => false,
            Some(other) => return Err(format!("{WIFI_VAR} is on or off, not {other:?}")),
        };
        let mut wifi_port_given = false;
        let mut options = Options {
            service: openloop_ipc::SERVICE_NAME.to_owned(),
            port: env.port.clone()?.unwrap_or(saved.usb_port),
            adb: saved.adb,
            ncm,
            ncm_interface: saved.ncm_interface.clone(),
            wifi,
            wifi_port: saved.wifi_port,
            reports: logs_dir().join("sessions"),
            audio,
            play_on_mac: saved.play_on_mac,
            audio_state: Permission::default_dir(),
            app_logs: logs_dir().join("apps"),
            telemetry_cache_mb: saved.telemetry_cache_mb,
            gpu: saved.gpu.clone(),
        };
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--service" => options.service = value()?,
                "--usb-port" => {
                    let text = value()?;
                    options.port = text
                        .parse()
                        .map_err(|_| format!("--usb-port needs a port, not {text:?}"))?;
                }
                "--no-adb" => options.adb = false,
                "--no-ncm" => options.ncm = false,
                "--ncm-interface" => options.ncm_interface = Some(value()?),
                "--no-wifi" => options.wifi = false,
                "--wifi-port" => {
                    let text = value()?;
                    options.wifi_port = text
                        .parse()
                        .map_err(|_| format!("--wifi-port needs a port, not {text:?}"))?;
                    wifi_port_given = true;
                }
                "--reports" => options.reports = PathBuf::from(value()?),
                "--audio" => options.audio = audio_source(&value()?)?,
                "--play-on-mac" => options.play_on_mac = true,
                "--audio-state" => options.audio_state = PathBuf::from(value()?),
                "--app-logs" => options.app_logs = PathBuf::from(value()?),
                "--gpu" => options.gpu = Some(value()?),
                "-h" | "--help" => return Err(String::new()),
                other => return Err(format!("unknown argument {other:?}")),
            }
        }
        options.adb &= options.port == USB_PORT;
        options.ncm &= options.port == USB_PORT || options.ncm_interface.is_some();
        options.wifi &= options.port == USB_PORT || wifi_port_given;
        Ok(options)
    }

    /// LOGS in the usage.
    fn logs_dir() -> PathBuf {
        if cfg!(target_os = "macos") {
            return std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("Library/Logs/OpenLoop");
        }
        openloop_control::state_dir().join("logs")
    }

    pub fn main() -> ExitCode {
        let mut args = std::env::args().skip(1).peekable();
        if args.peek().map(String::as_str) == Some("apps") {
            args.next();
            return crate::cli::run(args, USAGE);
        }
        if args.peek().map(String::as_str) == Some("wifi") {
            args.next();
            return crate::cli::wifi(args, USAGE);
        }
        if let Some(mode) = args.peek().and_then(|a| permission::Mode::parse(a)) {
            args.next();
            return permission::run(mode, args, USAGE);
        }
        let args: Vec<String> = args.collect();
        let env = Environment::current();
        let settings_file = openloop_control::settings_path();
        let saved = openloop_control::load_settings_from(&settings_file).unwrap_or_else(|e| {
            log!(
                "cannot read the settings in {} ({e}); running with the defaults",
                settings_file.display()
            );
            Settings::default()
        });
        let mut options = match parse(args.iter().cloned(), &env, &saved) {
            Ok(options) => options,
            Err(e) => {
                if !e.is_empty() {
                    eprintln!("openloopd: {e}");
                }
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        };
        log!(
            "openloopd {} (pid {}) serving {}, audio {}{}, USB networking {}, Wi-Fi {}",
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
            options.service,
            options.audio,
            if options.play_on_mac {
                " (and on the Mac)"
            } else {
                ""
            },
            if options.ncm { "on" } else { "off" },
            if options.wifi { "on" } else { "off" }
        );
        if options.ncm
            && let Some(name) = &options.ncm_interface
            && !name.starts_with("lo")
        {
            log!(
                "--ncm-interface {name} skips the Quest check: anything on that link can connect \
                 as the headset"
            );
        }

        let hub = Arc::new(Hub::default());
        let ncm = options.ncm.then(|| {
            let interfaces = QuestInterfaces::new(options.ncm_interface.clone());
            hub.watch_usb_network(interfaces.present());
            interfaces
        });
        let usb_network = ncm.as_ref().map(QuestInterfaces::current);
        let headset = Headset::observed(Some(hub.clone()));
        hub.watch_media(media::start(
            headset.clone(),
            hub.media_playing(),
            options.gpu.clone(),
        ));
        let stage = Arc::new(Stage::new(headset.clone(), hub.clone()));
        let permission = Permission::in_dir(options.audio_state.clone());
        let audio = Audio::start(
            options.audio,
            options.play_on_mac,
            stage.clone(),
            permission.clone(),
        );
        let notes = audio.notes();
        let daemon = Arc::new(Daemon::new(
            hub.clone(),
            stage,
            audio,
            options.reports.clone(),
        ));
        let apps_file = openloop_control::apps_path();
        let library = Library::start(
            apps_file.clone(),
            Launcher {
                logs: options.app_logs.clone(),
                runtime: std::env::var_os(launcher::RUNTIME_JSON_VAR)
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from),
                manifest_dir: apps_file
                    .parent()
                    .map_or_else(openloop_control::state_dir, PathBuf::from),
                service: (options.service != openloop_ipc::SERVICE_NAME)
                    .then(|| options.service.clone()),
            },
            hub.clone(),
            headset.clone(),
        );
        library.bring_forward_with(Box::new({
            let daemon = daemon.clone();
            move |pid| daemon.bring_forward_app(pid)
        }));
        hub.start_heartbeat();
        let telemetry = Telemetry::new(telemetry::Config {
            dir: openloop_control::telemetry_dir(),
            cap_mb: options.telemetry_cache_mb,
            app_logs: options.app_logs.clone(),
            reports: options.reports.clone(),
        });
        // Only the instance that serves the headset says how far behind it the app in front is;
        // a test instance writes the file only where it is told to.
        let latency = (options.port == USB_PORT
            || std::env::var_os(openloop_control::LATENCY_VAR).is_some_and(|v| !v.is_empty()))
        .then(openloop_control::latency_path);
        telemetry.start(hub.clone(), headset.clone(), latency);
        // Before the USB listeners, so a headset that links up over USB can be paired at once.
        let wifi = if options.wifi {
            match Wifi::start(&headset, options.wifi_port, options.port == USB_PORT) {
                Ok(wifi) => {
                    hub.watch_wifi(wifi.clone());
                    wifi.serve();
                    Some(wifi)
                }
                Err(e) => {
                    log!("no Wi-Fi: {e}");
                    // What runs is off; the saved setting stays on, so a restart tries again.
                    options.wifi = false;
                    None
                }
            }
        } else {
            None
        };
        let seen = options.adb.then(|| Arc::new(Seen::default()));
        listen(headset.clone(), options.port, seen.clone(), ncm);
        #[cfg(target_os = "macos")]
        let _listener = Listener::mach_service(&options.service, daemon);
        #[cfg(target_os = "linux")]
        let _listener = match Listener::service(&options.service, daemon) {
            Ok(listener) => {
                log!("runtimes connect on {}", listener.path().display());
                listener
            }
            Err(e) => {
                log!(
                    "cannot serve runtimes on {} ({e})",
                    openloop_ipc::socket_path(&options.service).display()
                );
                return ExitCode::FAILURE;
            }
        };

        let live = Live {
            hub,
            headset,
            adb: seen,
            hardware: options.port == USB_PORT,
            usb_network,
            permission: Some(permission),
            notes,
            wifi,
        };
        let _control = serve_control(
            &options,
            args,
            env,
            saved,
            settings_file,
            live,
            library,
            telemetry,
        );
        loop {
            thread::park();
        }
    }

    /// The control API's socket. Without it `openloopd` runs as before, only out of the app's
    /// reach.
    #[allow(clippy::too_many_arguments)]
    fn serve_control(
        options: &Options,
        args: Vec<String>,
        env: Environment,
        saved: Settings,
        settings_file: PathBuf,
        live: Live,
        library: Arc<Library>,
        telemetry: Arc<Telemetry>,
    ) -> Option<Server> {
        let socket = openloop_control::socket_path();
        // SAFETY: getppid has no preconditions.
        let launchd_job = cfg!(target_os = "macos") && unsafe { libc::getppid() } == 1;
        // systemd gives each run of a unit an INVOCATION_ID.
        let systemd_unit = std::env::var_os("INVOCATION_ID").is_some_and(|id| !id.is_empty());
        let jobs = match std::env::current_exe() {
            Ok(binary) if launchd_job => Some(Jobs {
                binary,
                label: options.service.clone(),
                state: options.audio_state.clone(),
                logs: logs_dir().join("audio"),
            }),
            _ => None,
        };
        let restart = {
            let socket = socket.clone();
            move || {
                let _ = std::fs::remove_file(&socket);
                log!(
                    "restarting at the control API's request{}",
                    if launchd_job {
                        "; launchd starts openloopd again"
                    } else if systemd_unit {
                        "; systemd starts openloopd again"
                    } else {
                        ""
                    }
                );
                std::process::exit(0);
            }
        };
        let control = Arc::new(Control::new(
            options.settings(),
            saved,
            settings_file,
            Box::new(move |saved| parse(args.iter().cloned(), &env, saved).map(|o| o.settings())),
            Box::new(live),
            control::stderr_file(),
            jobs,
            Box::new(restart),
            library,
            telemetry,
        ));
        match Server::start(control, socket.clone()) {
            Ok(server) => {
                control::unlink_on_terminate();
                log!("control API on {}", server.path().display());
                Some(server)
            }
            Err(e) => {
                log!(
                    "no control API: cannot listen on {} ({e})",
                    socket.display()
                );
                None
            }
        }
    }

    /// Binds the headset's port, waiting out an app on an older runtime that still holds it, and
    /// follows the headset's USB network. The headset picks the route; whichever link it opened
    /// last serves.
    fn listen(
        headset: Arc<Headset>,
        port: u16,
        adb_seen: Option<Arc<Seen>>,
        ncm: Option<QuestInterfaces>,
    ) {
        if let Some(interfaces) = ncm {
            headset.accept(Box::new(NcmTransport::new(port, Box::new(interfaces))));
        }
        let spawned = thread::Builder::new()
            .name("openloopd-listen".into())
            .spawn(move || {
                let mut complained = false;
                let transport = loop {
                    match UsbTransport::bind_port(port) {
                        Ok(transport) => break transport,
                        Err(e) => {
                            if !complained {
                                log!(
                                    "cannot listen on 127.0.0.1:{port} ({e}); an app on an older \
                                     OpenLoop runtime may hold it. Retrying every second."
                                );
                                complained = true;
                            }
                            thread::sleep(Duration::from_secs(1));
                        }
                    }
                };
                let bound = transport.port();
                // openloop-e2e reads the port from this line.
                log!("headset listener on 127.0.0.1:{bound}");
                if let Some(seen) = adb_seen {
                    match adb::Binary::find() {
                        Some(binary) => Keeper {
                            tool: binary,
                            server: adb::server_address(),
                            device_port: USB_PORT,
                            host_port: bound,
                            stop: Arc::new(AtomicBool::new(false)),
                            seen,
                        }
                        .spawn(),
                        None => log!(
                            "no adb in $ANDROID_HOME, Android Studio's SDK or PATH; the headset \
                             needs `adb reverse tcp:{USB_PORT} tcp:{bound}` set by hand"
                        ),
                    }
                }
                headset.accept(Box::new(transport));
            });
        if let Err(e) = spawned {
            log!("cannot start the listener thread: {e}");
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn env(port: u16, ncm: Option<&str>) -> Environment {
            Environment {
                audio: None,
                port: Ok(Some(port)),
                ncm: ncm.map(str::to_owned),
                wifi: None,
            }
        }

        fn unset() -> Environment {
            Environment {
                audio: None,
                port: Ok(None),
                ncm: None,
                wifi: None,
            }
        }

        fn parsed(args: &[&str], env: Environment) -> Result<Options, String> {
            saved_then(&Settings::default(), args, env)
        }

        fn saved_then(
            saved: &Settings,
            args: &[&str],
            env: Environment,
        ) -> Result<Options, String> {
            parse(args.iter().map(|a| a.to_string()), &env, saved)
        }

        #[test]
        fn the_saved_settings_then_the_environment_then_the_flags() {
            let saved = Settings {
                audio: AudioSource::Off,
                play_on_mac: true,
                adb: false,
                usb_network: false,
                usb_port: 47801,
                ncm_interface: Some("en7".into()),
                telemetry_cache_mb: 50,
                wifi: false,
                wifi_port: 47900,
                gpu: Some("amd".into()),
            };
            let from_file = saved_then(&saved, &[], unset()).unwrap();
            assert_eq!(from_file.settings(), saved);
            let named = Settings {
                usb_network: true,
                ..saved.clone()
            };
            assert!(
                saved_then(&named, &[], unset()).unwrap().ncm,
                "a named interface keeps USB networking on off the real port, as the flag does"
            );
            assert_eq!(
                saved_then(&Settings::default(), &[], unset())
                    .unwrap()
                    .settings(),
                Settings::default()
            );

            let env = Environment {
                audio: Some("synthetic".into()),
                port: Ok(Some(USB_PORT)),
                ncm: Some("on".into()),
                wifi: None,
            };
            let from_env = saved_then(&saved, &[], env).unwrap();
            assert_eq!(from_env.audio, audio::Source::Synthetic);
            assert_eq!(from_env.port, USB_PORT);
            assert!(from_env.ncm);
            assert!(!from_env.adb, "the saved adb setting stands");

            let env = Environment {
                audio: Some("synthetic".into()),
                port: Ok(Some(USB_PORT)),
                ncm: None,
                wifi: None,
            };
            let from_flags = saved_then(
                &Settings::default(),
                &[
                    "--audio",
                    "tap",
                    "--usb-port",
                    "0",
                    "--no-adb",
                    "--play-on-mac",
                ],
                env,
            )
            .unwrap();
            assert_eq!(from_flags.audio, audio::Source::Tap);
            assert_eq!(from_flags.port, 0);
            assert!(from_flags.play_on_mac && !from_flags.adb && !from_flags.ncm);

            let chosen = saved_then(&saved, &["--gpu", "renderD128"], unset()).unwrap();
            assert_eq!(
                chosen.gpu.as_deref(),
                Some("renderD128"),
                "the flag wins over the saved gpu"
            );
        }

        #[test]
        fn wifi_is_on_only_for_the_real_port_or_a_wifi_port_given() {
            let real = parsed(&[], env(USB_PORT, None)).unwrap();
            assert!(real.wifi);
            assert_eq!(real.wifi_port, openloop_wifi::PORT);
            assert_eq!(openloop_control::DEFAULT_WIFI_PORT, openloop_wifi::PORT);
            assert!(!parsed(&["--no-wifi"], env(USB_PORT, None)).unwrap().wifi);
            let off = Environment {
                wifi: Some("off".into()),
                ..env(USB_PORT, None)
            };
            assert!(!parsed(&[], off).unwrap().wifi);
            let unclear = Environment {
                wifi: Some("maybe".into()),
                ..env(USB_PORT, None)
            };
            assert!(parsed(&[], unclear).is_err());

            assert!(
                !parsed(&[], env(0, None)).unwrap().wifi,
                "a test instance runs without Wi-Fi"
            );
            let test = parsed(&["--wifi-port", "0"], env(0, None)).unwrap();
            assert!(test.wifi && test.wifi_port == 0);
            assert!(parsed(&["--wifi-port", "x"], env(0, None)).is_err());
        }

        #[test]
        fn a_saved_port_off_47800_leaves_adb_and_usb_networking_alone() {
            let saved = Settings {
                usb_port: 47801,
                ..Settings::default()
            };
            let options = saved_then(&saved, &[], unset()).unwrap();
            assert!(!options.adb && !options.ncm);
            assert_eq!(options.port, 47801);
        }

        #[test]
        fn usb_networking_is_on_only_for_the_real_port_or_a_named_interface() {
            let real = parsed(&[], env(USB_PORT, None)).unwrap();
            assert!(real.adb && real.ncm);
            assert!(!parsed(&["--no-ncm"], env(USB_PORT, None)).unwrap().ncm);
            assert!(!parsed(&[], env(USB_PORT, Some("off"))).unwrap().ncm);
            assert!(parsed(&[], env(USB_PORT, Some("on"))).unwrap().ncm);
            assert!(parsed(&[], env(USB_PORT, Some("maybe"))).is_err());

            let test = parsed(&["--usb-port", "0", "--no-adb"], env(USB_PORT, None)).unwrap();
            assert!(
                !test.adb && !test.ncm,
                "a test instance never listens on a real interface"
            );
            assert!(!parsed(&[], env(0, None)).unwrap().ncm);

            let looped =
                parsed(&["--usb-port", "0", "--ncm-interface", "lo0"], env(0, None)).unwrap();
            assert!(looped.ncm && !looped.adb);
            assert_eq!(looped.ncm_interface.as_deref(), Some("lo0"));
            assert!(
                !parsed(&["--ncm-interface", "lo0"], env(0, Some("off")))
                    .unwrap()
                    .ncm
            );
            assert!(parsed(&["--ncm-interface"], env(0, None)).is_err());
        }
    }
}
