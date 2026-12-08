//! The app library: apps registered with `openloopd` that the headset lists and starts on the
//! Mac (docs/ARCHITECTURE.md § App library). The registry lives in `apps.json`; a thread of its
//! own launches, stops and keeps the headset's copy of the list current. Nothing here runs on
//! the link thread: the headset's requests arrive as `Event`s.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use openloop_control::{AppEntry, Launch, RegisteredApp, valid_app_id};
use openloop_protocol::{LibraryApp, MAX_LIBRARY_APPS, Message};
use openloop_stream::Headset;

use crate::daemon::Hub;
use crate::icon::{self, Icon};
use crate::launch::{self, Launcher};
use crate::log;

/// How long a stopped app has between SIGTERM and SIGKILL.
pub(crate) const STOP_GRACE: Duration = Duration::from_secs(5);
/// How often the library thread looks for a stop to escalate and for what the headset shows to
/// have changed.
const TICK: Duration = Duration::from_millis(250);
const MAX_NAME: usize = 100;

/// What the library thread is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A new link, or none: what the headset was sent is forgotten.
    Link,
    /// The headset said hello: it gets the list and the icons.
    Greeted,
    /// The wearer asked to start app number `0`.
    Launch(u32),
    Stop(u32),
    /// Something the headset is shown may have changed.
    Changed,
    /// To tell the wearer about app number `0`.
    Notice(u32, String),
}

/// Puts the OpenXR session of process `pid` (or of its process group) in front; false if it
/// has none.
pub type BringForward = dyn Fn(u32) -> bool + Send + Sync;

/// What a launch did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launched {
    Started {
        pid: u32,
    },
    /// It was running; its session is now in front.
    Fronted {
        pid: u32,
    },
    /// It was running, with no OpenXR session to put in front.
    NoSession {
        pid: u32,
    },
}

/// Whether `app` may be registered.
pub fn validate(app: &RegisteredApp) -> Result<(), String> {
    if !valid_app_id(&app.id) {
        return Err(format!(
            "{:?} is not an app id: use 1 to 64 of a-z, 0-9 and -, not starting with -.",
            app.id
        ));
    }
    let name = app.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(format!(
            "An app's name is 1 to {MAX_NAME} printable characters, not {:?}.",
            app.name
        ));
    }
    let absolute = |what: &str, path: &Path| {
        if path.is_absolute() {
            Ok(())
        } else {
            Err(format!(
                "The {what} must be an absolute path, not {}.",
                path.display()
            ))
        }
    };
    if let Some(icon) = &app.icon {
        absolute("icon", icon)?;
    }
    let nul = |text: &str| text.contains('\0');
    match &app.launch {
        Launch::Bundle { path, args } => {
            absolute("bundle", path)?;
            if args.iter().any(|a| nul(a)) {
                return Err("An argument holds a NUL character.".into());
            }
        }
        Launch::Command {
            program,
            args,
            cwd,
            env,
        } => {
            absolute("program", program)?;
            if let Some(cwd) = cwd {
                absolute("working directory", cwd)?;
            }
            if args.iter().any(|a| nul(a)) {
                return Err("An argument holds a NUL character.".into());
            }
            for (key, value) in env {
                if key.is_empty() || key.contains('=') || nul(key) || nul(value) {
                    return Err(format!("{key:?} cannot name an environment variable."));
                }
            }
        }
    }
    Ok(())
}

/// One run of an app `openloopd` started.
struct Run {
    child: Child,
    pid: u32,
    started_ms: u64,
    /// When it was asked to stop, the time it is killed at.
    stop_by: Option<Instant>,
    killed: bool,
}

struct Entry {
    /// Its number on the headset's link, unique for this run of `openloopd`.
    number: u32,
    app: RegisteredApp,
    /// Changes whenever what its icon is made from may have.
    icon_revision: u64,
    /// The icon made for `icon_revision`, `None` inside if it has none.
    icon: Option<(u64, Option<Arc<Icon>>)>,
    run: Option<Run>,
    last_error: Option<String>,
}

/// The registered apps, in registration order, with their numbers.
#[derive(Default)]
struct Registry {
    entries: Vec<Entry>,
    next_number: u32,
    next_revision: u64,
}

impl Registry {
    /// The valid apps in `apps`, and what was wrong with the rest.
    fn from_apps(apps: Vec<RegisteredApp>) -> (Registry, Vec<String>) {
        let mut registry = Registry {
            next_number: 1,
            ..Registry::default()
        };
        let mut problems = Vec::new();
        for app in apps {
            if registry.find(&app.id).is_some() {
                problems.push(format!(
                    "{:?} is registered twice; the first stands",
                    app.id
                ));
                continue;
            }
            match registry.register(app.clone()) {
                Ok(_) => {}
                Err(e) => problems.push(format!("{:?} skipped: {e}", app.id)),
            }
        }
        (registry, problems)
    }

    fn apps(&self) -> Vec<RegisteredApp> {
        self.entries.iter().map(|e| e.app.clone()).collect()
    }

    fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.app.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.app.id == id)
    }

    fn number_mut(&mut self, number: u32) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.number == number)
    }

    fn revision(&mut self) -> u64 {
        self.next_revision += 1;
        self.next_revision
    }

    /// Adds `app`, or replaces the app with its id, keeping that one's number and run.
    fn register(&mut self, app: RegisteredApp) -> Result<u32, String> {
        validate(&app)?;
        let revision = self.revision();
        if let Some(entry) = self.find_mut(&app.id) {
            if entry.app.icon != app.icon || entry.app.launch != app.launch {
                entry.icon_revision = revision;
                entry.icon = None;
            }
            entry.app = app;
            return Ok(entry.number);
        }
        if self.entries.len() >= MAX_LIBRARY_APPS {
            return Err(format!(
                "The library holds at most {MAX_LIBRARY_APPS} apps."
            ));
        }
        let number = self.next_number;
        self.next_number += 1;
        self.entries.push(Entry {
            number,
            app,
            icon_revision: revision,
            icon: None,
            run: None,
            last_error: None,
        });
        Ok(number)
    }

    fn remove(&mut self, id: &str) -> Result<(), String> {
        let at = self
            .entries
            .iter()
            .position(|e| e.app.id == id)
            .ok_or_else(|| unknown(id))?;
        if self.entries[at].run.is_some() {
            return Err(format!(
                "{} is running; stop it before removing it.",
                self.entries[at].app.name
            ));
        }
        self.entries.remove(at);
        Ok(())
    }

    /// The list as the headset gets it. `front` holds the foreground session's pids and their
    /// process groups.
    fn listing(&self, front: &[i32]) -> Vec<LibraryApp> {
        self.entries
            .iter()
            .map(|e| LibraryApp {
                id: e.number,
                name: e.app.name.clone(),
                running: e.run.is_some(),
                in_front: in_front(e, front),
            })
            .collect()
    }

    fn icons(&self) -> Vec<(u32, u64)> {
        self.entries
            .iter()
            .map(|e| (e.number, e.icon_revision))
            .collect()
    }
}

fn in_front(entry: &Entry, front: &[i32]) -> bool {
    entry
        .run
        .as_ref()
        .is_some_and(|run| front.contains(&(run.pid as i32)))
}

fn name_of(apps: &[RegisteredApp], id: &str) -> String {
    apps.iter()
        .find(|a| a.id == id)
        .map_or_else(|| id.to_owned(), |a| a.name.clone())
}

fn unknown(id: &str) -> String {
    format!("No app {id:?} is registered.")
}

/// What the current link's headset was sent.
#[derive(Default)]
pub struct LinkView {
    list: Option<Vec<LibraryApp>>,
    /// The icon revision each app number was sent with, or found to have none at.
    icons: HashMap<u32, u64>,
}

impl LinkView {
    /// Sends `list` if it is not what the headset has, then each icon it has not had. Stops at
    /// the first send that fails, to go on at the next call.
    pub fn update(
        &mut self,
        list: Vec<LibraryApp>,
        revisions: &[(u32, u64)],
        mut icon: impl FnMut(u32) -> Option<Arc<Icon>>,
        mut send: impl FnMut(Message) -> bool,
    ) {
        if self.list.as_ref() != Some(&list) {
            if !send(Message::Library(list.clone())) {
                return;
            }
            self.list = Some(list);
        }
        for &(number, revision) in revisions {
            if self.icons.get(&number) == Some(&revision) {
                continue;
            }
            if let Some(icon) = icon(number) {
                let message = Message::AppIcon {
                    id: number,
                    size: icon.size,
                    rgba: icon.rgba.clone(),
                };
                if !send(message) {
                    return;
                }
            }
            self.icons.insert(number, revision);
        }
    }
}

pub struct Library {
    registry: Mutex<Registry>,
    file: PathBuf,
    launcher: Launcher,
    hub: Arc<Hub>,
    events: Sender<Event>,
    bring_forward: OnceLock<Box<BringForward>>,
}

impl Library {
    /// Loads the library from `file` and starts its thread, which sends through `headset`.
    pub fn start(
        file: PathBuf,
        launcher: Launcher,
        hub: Arc<Hub>,
        headset: Arc<Headset>,
    ) -> Arc<Library> {
        let apps = openloop_control::load_apps_from(&file).unwrap_or_else(|e| {
            log!(
                "cannot read the app library in {} ({e}); starting with none",
                file.display()
            );
            Vec::new()
        });
        let (registry, problems) = Registry::from_apps(apps);
        for problem in problems {
            log!("app library: {problem}");
        }
        let (events, receiver) = mpsc::channel();
        hub.watch_library(events.clone());
        let library = Arc::new(Library {
            registry: Mutex::new(registry),
            file,
            launcher,
            hub,
            events,
            bring_forward: OnceLock::new(),
        });
        let weak = Arc::downgrade(&library);
        let spawned = thread::Builder::new()
            .name("openloopd-library".into())
            .spawn(move || serve(weak, headset, receiver));
        if let Err(e) = spawned {
            log!("cannot start the app library's thread: {e}");
        }
        library
    }

    /// How a launch of a running app puts it in front.
    pub fn bring_forward_with(&self, bring_forward: Box<BringForward>) {
        let _ = self.bring_forward.set(bring_forward);
    }

    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// The foreground session's pids and their process groups, gathered before the registry's
    /// lock is taken.
    fn front(&self) -> Vec<i32> {
        let mut front = Vec::new();
        for pid in self.hub.foreground_pids() {
            front.push(pid);
            // SAFETY: getpgid has no memory preconditions.
            let group = unsafe { libc::getpgid(pid) };
            if group > 0 {
                front.push(group);
            }
        }
        front
    }

    /// Every app and what it is doing, as `Status` shows it.
    pub fn entries(&self) -> Vec<AppEntry> {
        let front = self.front();
        self.registry()
            .entries
            .iter()
            .map(|e| AppEntry {
                app: e.app.clone(),
                running: e.run.is_some(),
                pid: e.run.as_ref().map(|r| r.pid),
                started_ms: e.run.as_ref().map(|r| r.started_ms),
                in_front: in_front(e, &front),
                last_error: e.last_error.clone(),
            })
            .collect()
    }

    fn save(&self, apps: &[RegisteredApp]) -> Result<(), String> {
        openloop_control::save_apps_to(&self.file, apps)
            .map_err(|e| format!("Cannot save {}: {e}.", self.file.display()))
    }

    /// Adds `app`, or replaces the app with its id; saved before it takes effect.
    pub fn register(&self, app: RegisteredApp) -> Result<String, String> {
        validate(&app)?;
        let id = app.id.clone();
        let mut registry = self.registry();
        let mut apps = registry.apps();
        let full = apps.len() >= MAX_LIBRARY_APPS;
        match apps.iter_mut().find(|a| a.id == id) {
            Some(old) => *old = app.clone(),
            None if full => {
                return Err(format!(
                    "The library holds at most {MAX_LIBRARY_APPS} apps."
                ));
            }
            None => apps.push(app.clone()),
        }
        self.save(&apps)?;
        registry.register(app)?;
        drop(registry);
        log!("app library: registered {id}");
        self.tell(Event::Changed);
        Ok(format!("Registered {}.", name_of(&apps, &id)))
    }

    /// Removes app `id`, which must not be running.
    pub fn remove(&self, id: &str) -> Result<String, String> {
        let mut registry = self.registry();
        let entry = registry.find(id).ok_or_else(|| unknown(id))?;
        if entry.run.is_some() {
            return Err(format!(
                "{} is running; stop it before removing it.",
                entry.app.name
            ));
        }
        let name = entry.app.name.clone();
        let mut apps = registry.apps();
        apps.retain(|a| a.id != id);
        self.save(&apps)?;
        registry.remove(id)?;
        drop(registry);
        log!("app library: removed {id}");
        self.tell(Event::Changed);
        Ok(format!("Removed {name}."))
    }

    /// Starts app `id`, or, if it runs already, puts its session in front.
    pub fn launch(self: &Arc<Self>, id: &str) -> Result<Launched, String> {
        let app = {
            let registry = self.registry();
            let entry = registry.find(id).ok_or_else(|| unknown(id))?;
            if let Some(run) = &entry.run {
                let (pid, app) = (run.pid, entry.app.clone());
                drop(registry);
                return Ok(self.front_running(&app, pid));
            }
            entry.app.clone()
        };
        let command = self.launcher.command(&app);
        let mut registry = self.registry();
        let entry = registry.find_mut(id).ok_or_else(|| unknown(id))?;
        if let Some(run) = &entry.run {
            let pid = run.pid;
            drop(registry);
            return Ok(self.front_running(&app, pid));
        }
        let spawned = command
            .and_then(|mut command| command.spawn().map_err(|e| format!("cannot start it: {e}")));
        let result = match spawned {
            Ok(child) => {
                let pid = child.id();
                entry.run = Some(Run {
                    child,
                    pid,
                    started_ms: crate::log::unix_ms(),
                    stop_by: None,
                    killed: false,
                });
                entry.last_error = None;
                let number = entry.number;
                drop(registry);
                log!(
                    "app library: started {id} (pid {pid}), output in {}",
                    self.launcher.log_file(id).display()
                );
                self.watch(number, pid);
                Ok(Launched::Started { pid })
            }
            Err(e) => {
                entry.last_error = Some(e.clone());
                drop(registry);
                log!("app library: {id}: {e}");
                Err(format!("{} did not start: {e}.", app.name))
            }
        };
        self.tell(Event::Changed);
        result
    }

    /// Puts running `app`'s session in front, and a bundle's windows in front on the Mac.
    fn front_running(&self, app: &RegisteredApp, pid: u32) -> Launched {
        if let Launch::Bundle { path, .. } = &app.launch {
            // LaunchServices activates the instance already running rather than starting
            // another, since that process checked in with it as this bundle.
            let opened = Command::new("/usr/bin/open")
                .arg("-a")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(mut open) = opened {
                thread::spawn(move || open.wait());
            }
        }
        let fronted = self.bring_forward.get().is_some_and(|bring| bring(pid));
        self.tell(Event::Changed);
        if fronted {
            Launched::Fronted { pid }
        } else {
            Launched::NoSession { pid }
        }
    }

    /// `launch`'s outcome as a sentence for a person.
    pub fn describe(&self, id: &str, launched: &Launched) -> String {
        let name = self
            .registry()
            .find(id)
            .map_or_else(|| id.to_owned(), |e| e.app.name.clone());
        match launched {
            Launched::Started { pid } => format!("Started {name} (pid {pid})."),
            Launched::Fronted { pid } => {
                format!("{name} is already running (pid {pid}); it is now in front.")
            }
            Launched::NoSession { pid } => {
                format!("{name} is already running (pid {pid}) but has no OpenXR session to show.")
            }
        }
    }

    /// Asks app `id` to quit: SIGTERM to its process group now, SIGKILL after `STOP_GRACE`.
    pub fn stop(&self, id: &str) -> Result<String, String> {
        let mut registry = self.registry();
        let entry = registry.find_mut(id).ok_or_else(|| unknown(id))?;
        let Some(run) = entry.run.as_mut() else {
            return Ok(format!("{} is not running.", entry.app.name));
        };
        if run.stop_by.is_none() {
            launch::signal(run.pid, libc::SIGTERM);
            run.stop_by = Some(Instant::now() + STOP_GRACE);
            log!("app library: asked {id} (pid {}) to quit", run.pid);
        }
        Ok(format!(
            "Asked {} (pid {}) to quit.",
            entry.app.name, run.pid
        ))
    }

    fn by_number(&self, number: u32) -> Option<String> {
        self.registry()
            .entries
            .iter()
            .find(|e| e.number == number)
            .map(|e| e.app.id.clone())
    }

    /// Kills each app that has outlived its stop's grace period.
    fn escalate(&self) {
        let now = Instant::now();
        for entry in &mut self.registry().entries {
            if let Some(run) = entry.run.as_mut()
                && !run.killed
                && run.stop_by.is_some_and(|by| now >= by)
            {
                launch::signal(run.pid, libc::SIGKILL);
                run.killed = true;
                log!(
                    "app library: {} (pid {}) did not quit within {} s; killed it",
                    entry.app.id,
                    run.pid,
                    STOP_GRACE.as_secs()
                );
            }
        }
    }

    /// Reaps run `pid` of app `number` once it exits, on a thread of its own.
    fn watch(self: &Arc<Self>, number: u32, pid: u32) {
        let library = self.clone();
        let spawned = thread::Builder::new()
            .name("openloopd-app-wait".into())
            .spawn(move || library.reap(number, pid));
        if let Err(e) = spawned {
            log!("app library: cannot watch pid {pid}: {e}");
        }
    }

    fn reap(&self, number: u32, pid: u32) {
        let _ = launch::wait_exited(pid);
        let mut registry = self.registry();
        let Some(entry) = registry.number_mut(number) else {
            return;
        };
        if entry.run.as_ref().map(|r| r.pid) != Some(pid) {
            return;
        }
        let Some(mut run) = entry.run.take() else {
            return;
        };
        let failure = match run.child.wait() {
            Ok(status) => launch::failure(status),
            Err(e) => Some(format!("could not be waited for: {e}")),
        };
        let asked = run.stop_by.is_some();
        let outcome = if run.killed {
            Some(format!(
                "did not quit within {} s of being asked and was killed",
                STOP_GRACE.as_secs()
            ))
        } else if asked {
            None
        } else {
            failure
        };
        entry.last_error = outcome.clone();
        let (id, name) = (entry.app.id.clone(), entry.app.name.clone());
        drop(registry);
        match &outcome {
            Some(how) => log!("app library: {id} (pid {pid}) {how}"),
            None => log!("app library: {id} (pid {pid}) quit"),
        }
        if let Some(how) = outcome
            && !asked
        {
            self.tell(Event::Notice(number, format!("{name} {how}.")));
        }
        self.tell(Event::Changed);
    }

    /// App `id`'s icon, made and kept the first time it is asked for.
    pub fn icon(&self, id: &str) -> Result<Option<Arc<Icon>>, String> {
        let number = self
            .registry()
            .find(id)
            .map(|e| e.number)
            .ok_or_else(|| unknown(id))?;
        Ok(self.icon_of(number))
    }

    fn icon_of(&self, number: u32) -> Option<Arc<Icon>> {
        let (app, revision) = {
            let mut registry = self.registry();
            let entry = registry.number_mut(number)?;
            if let Some((revision, icon)) = &entry.icon
                && *revision == entry.icon_revision
            {
                return icon.clone();
            }
            (entry.app.clone(), entry.icon_revision)
        };
        // Made outside the lock: sips may take a moment.
        let made = icon::source(&app).and_then(|path| match icon::load(&path) {
            Ok(icon) => Some(Arc::new(icon)),
            Err(e) => {
                log!("app library: {} has no icon: {e}", app.id);
                None
            }
        });
        if let Some(entry) = self.registry().number_mut(number)
            && entry.icon_revision == revision
        {
            entry.icon = Some((revision, made.clone()));
        }
        made
    }

    /// The list and icon revisions as the headset is to have them.
    fn listing(&self) -> (Vec<LibraryApp>, Vec<(u32, u64)>) {
        let front = self.front();
        let registry = self.registry();
        (registry.listing(&front), registry.icons())
    }
}

/// The library thread: acts on the headset's requests and keeps its copy current. It ends once
/// the library is gone.
fn serve(library: Weak<Library>, headset: Arc<Headset>, events: Receiver<Event>) {
    let mut view = LinkView::default();
    loop {
        let event = match events.recv_timeout(TICK) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let Some(library) = library.upgrade() else {
            return;
        };
        match event {
            Some(Event::Link) | Some(Event::Greeted) => view = LinkView::default(),
            Some(Event::Launch(number)) => {
                let result = match library.by_number(number) {
                    Some(id) => match library.launch(&id) {
                        Ok(launched @ Launched::NoSession { .. }) => {
                            Err(library.describe(&id, &launched))
                        }
                        other => other.map(drop),
                    },
                    None => Err("That app is no longer in the library.".to_owned()),
                };
                if let Err(text) = result {
                    headset.send(&Message::AppNotice { id: number, text });
                }
            }
            Some(Event::Stop(number)) => {
                let result = match library.by_number(number) {
                    Some(id) => library.stop(&id).map(drop),
                    None => Err("That app is no longer in the library.".to_owned()),
                };
                if let Err(text) = result {
                    headset.send(&Message::AppNotice { id: number, text });
                }
            }
            Some(Event::Notice(number, text)) => {
                headset.send(&Message::AppNotice { id: number, text });
            }
            Some(Event::Changed) | None => {}
        }
        library.escalate();
        if headset.state().greeted() {
            let (list, revisions) = library.listing();
            view.update(
                list,
                &revisions,
                |number| library.icon_of(number),
                |message| headset.send(&message),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn command(id: &str, script: &str) -> RegisteredApp {
        RegisteredApp {
            id: id.into(),
            name: id.to_uppercase(),
            launch: Launch::Command {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script.into()],
                cwd: None,
                env: vec![("OPENLOOP_TEST_VALUE".into(), "seven".into())],
            },
            icon: None,
            openloop_runtime: true,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("olc-lib-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn library(dir: &Path) -> Arc<Library> {
        let manifest = dir.join("runtime.json");
        fs::write(&manifest, "{}").unwrap();
        Library::start(
            dir.join("apps.json"),
            Launcher {
                logs: dir.join("logs"),
                runtime: Some(manifest),
                manifest_dir: dir.to_owned(),
                service: Some("dev.openloop.test".into()),
            },
            Arc::new(Hub::default()),
            Headset::detached(),
        )
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "{what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn entry(library: &Library, id: &str) -> AppEntry {
        library
            .entries()
            .into_iter()
            .find(|e| e.app.id == id)
            .unwrap()
    }

    #[test]
    fn registrations_are_checked() {
        assert!(validate(&command("ok", "true")).is_ok());
        let mut bad = vec![
            RegisteredApp {
                id: "Bad".into(),
                ..command("x", "")
            },
            RegisteredApp {
                name: "  ".into(),
                ..command("x", "")
            },
            RegisteredApp {
                icon: Some("icon.png".into()),
                ..command("x", "")
            },
            RegisteredApp {
                launch: Launch::Bundle {
                    path: "Foo.app".into(),
                    args: vec![],
                },
                ..command("x", "")
            },
        ];
        let mut env = command("x", "");
        if let Launch::Command { env, .. } = &mut env.launch {
            env.push(("A=B".into(), "c".into()));
        }
        bad.push(env);
        for app in bad {
            assert!(validate(&app).is_err(), "{app:?}");
        }
    }

    #[test]
    fn numbers_stay_with_their_apps_and_are_never_reused() {
        let (mut registry, problems) = Registry::from_apps(vec![
            command("one", ""),
            command("two", ""),
            command("one", "again"),
            RegisteredApp {
                id: "-bad".into(),
                ..command("x", "")
            },
        ]);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert_eq!(
            registry.icons().iter().map(|i| i.0).collect::<Vec<_>>(),
            [1, 2]
        );
        let revision = registry.find("one").unwrap().icon_revision;
        assert_eq!(registry.register(command("one", "")).unwrap(), 1);
        assert_eq!(
            registry.find("one").unwrap().icon_revision,
            revision,
            "the same launch and icon keep the icon"
        );
        assert_eq!(registry.register(command("one", "changed")).unwrap(), 1);
        assert_ne!(registry.find("one").unwrap().icon_revision, revision);
        registry.remove("two").unwrap();
        assert_eq!(registry.register(command("three", "")).unwrap(), 3);
        assert_eq!(registry.register(command("two", "")).unwrap(), 4);
        assert!(registry.remove("nobody").is_err());
    }

    #[test]
    fn the_headset_is_sent_the_list_on_change_and_each_icon_once() {
        let (registry, _) = Registry::from_apps(vec![command("one", ""), command("two", "")]);
        let icon = Arc::new(Icon {
            size: 1,
            rgba: vec![1, 2, 3, 4],
        });
        let mut view = LinkView::default();
        let mut sent = Vec::new();
        let icons = |number: u32| (number == 1).then(|| icon.clone());
        view.update(registry.listing(&[]), &registry.icons(), icons, |m| {
            sent.push(m);
            true
        });
        assert_eq!(sent.len(), 2, "the list and the one icon there is");
        let Message::Library(list) = &sent[0] else {
            panic!("{:?}", sent[0]);
        };
        assert_eq!(list[1].name, "TWO");
        assert!(matches!(sent[1], Message::AppIcon { id: 1, size: 1, .. }));

        sent.clear();
        view.update(registry.listing(&[]), &registry.icons(), icons, |m| {
            sent.push(m);
            true
        });
        assert!(sent.is_empty(), "nothing changed");

        let mut changed = registry.listing(&[]);
        changed[0].running = true;
        view.update(changed, &registry.icons(), icons, |m| {
            sent.push(m);
            true
        });
        assert!(matches!(&sent[..], [Message::Library(_)]), "{sent:?}");

        let mut fresh = LinkView::default();
        let mut tries = 0;
        fresh.update(registry.listing(&[]), &registry.icons(), icons, |_| {
            tries += 1;
            false
        });
        assert_eq!(tries, 1, "a failed send stops there");
    }

    #[test]
    fn the_library_is_kept_in_its_file() {
        let dir = temp_dir("file");
        let library = library(&dir);
        library.register(command("one", "true")).unwrap();
        library.register(command("two", "true")).unwrap();
        assert!(library.register(command("Bad", "")).is_err());
        library.remove("one").unwrap();
        let saved = openloop_control::load_apps_from(&dir.join("apps.json")).unwrap();
        assert_eq!(saved, [command("two", "true")]);
        drop(library);

        fs::write(dir.join("apps.json"), "{ broken").unwrap();
        let broken = self::library(&dir);
        assert!(broken.entries().is_empty(), "a broken file starts empty");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_app_starts_runs_once_and_its_end_is_recorded() {
        let dir = temp_dir("run");
        let library = library(&dir);
        library
            .register(command(
                "quick",
                "echo \"runtime=$XR_RUNTIME_JSON value=$OPENLOOP_TEST_VALUE service=$OPENLOOP_SERVICE dir=$(pwd)\"; exit 3",
            ))
            .unwrap();
        library.launch("quick").unwrap();
        wait_until("the quick app never ended", || {
            !entry(&library, "quick").running
        });
        assert_eq!(
            entry(&library, "quick").last_error.as_deref(),
            Some("exited with status 3")
        );
        let log = fs::read_to_string(dir.join("logs/quick.log")).unwrap();
        // /bin is a link to /usr/bin on some Linux systems, and the shell reports where it is.
        let bin = fs::canonicalize("/bin").unwrap();
        assert!(
            log.contains(&format!(
                "runtime={} value=seven service=dev.openloop.test dir={}",
                dir.join("runtime.json").display(),
                bin.display()
            )),
            "{log}"
        );

        library.register(command("long", "exec sleep 30")).unwrap();
        let Launched::Started { pid } = library.launch("long").unwrap() else {
            panic!("not started");
        };
        let running = entry(&library, "long");
        assert!(running.running && running.pid == Some(pid) && running.started_ms.is_some());
        assert_eq!(
            library.launch("long").unwrap(),
            Launched::NoSession { pid },
            "one run at a time, and it has no session to put in front"
        );
        let fronted = Arc::new(Mutex::new(None));
        library.bring_forward_with(Box::new({
            let fronted = fronted.clone();
            move |pid| {
                *fronted.lock().unwrap() = Some(pid);
                true
            }
        }));
        assert_eq!(
            library.launch("long").unwrap(),
            Launched::Fronted { pid },
            "launching a running app brings it forward"
        );
        assert_eq!(*fronted.lock().unwrap(), Some(pid));
        assert_eq!(
            library.describe("long", &Launched::Started { pid }),
            format!("Started LONG (pid {pid}).")
        );
        assert!(library.remove("long").is_err(), "a running app stays");
        library.stop("long").unwrap();
        wait_until("SIGTERM did not stop it", || {
            !entry(&library, "long").running
        });
        assert_eq!(
            entry(&library, "long").last_error,
            None,
            "a stop is no failure"
        );
        assert!(library.stop("long").unwrap().contains("not running"));

        library
            .register(RegisteredApp {
                launch: Launch::Command {
                    program: dir.join("missing"),
                    args: vec![],
                    cwd: None,
                    env: vec![],
                },
                ..command("missing", "")
            })
            .unwrap();
        assert!(library.launch("missing").is_err());
        assert!(entry(&library, "missing").last_error.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_app_that_ignores_sigterm_is_killed() {
        let dir = temp_dir("kill");
        let library = library(&dir);
        library
            .register(command(
                "stubborn",
                "trap '' TERM; while :; do sleep 0.1; done",
            ))
            .unwrap();
        library.launch("stubborn").unwrap();
        // Give the shell time to install its trap.
        thread::sleep(Duration::from_millis(300));
        library.stop("stubborn").unwrap();
        let deadline = Instant::now() + STOP_GRACE + Duration::from_secs(5);
        while entry(&library, "stubborn").running {
            assert!(Instant::now() < deadline, "never killed");
            thread::sleep(Duration::from_millis(50));
        }
        assert!(
            entry(&library, "stubborn")
                .last_error
                .unwrap()
                .contains("killed")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_icon_is_made_once_per_registration() {
        let dir = temp_dir("icon");
        let library = library(&dir);
        let path = dir.join("icon.png");
        fs::write(&path, crate::icon::tests::png(64, 64)).unwrap();
        library
            .register(RegisteredApp {
                icon: Some(path.clone()),
                ..command("pic", "")
            })
            .unwrap();
        let icon = library.icon("pic").unwrap().unwrap();
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
        fs::remove_file(&path).unwrap();
        assert!(library.icon("pic").unwrap().is_some(), "kept");
        library
            .register(RegisteredApp {
                icon: Some(dir.join("other.png")),
                ..command("pic", "")
            })
            .unwrap();
        assert!(library.icon("pic").unwrap().is_none(), "made again");
        assert!(library.icon("nobody").is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
