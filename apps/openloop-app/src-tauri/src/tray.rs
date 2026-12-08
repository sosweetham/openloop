//! The tray (menu-bar) icon: a status line kept current from its own thread, and the actions
//! that make sense with the window closed.

use std::thread;
use std::time::Duration;

use openloop_control::{Request, Response, Route, Status};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter};

use crate::control::{self, CallError};

const POLL: Duration = Duration::from_secs(2);
/// A menu item that launches the library's app with the id that follows.
const LAUNCH: &str = "launch:";

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let line = MenuItem::with_id(app, "status", "Checking openloopd…", false, None::<&str>)?;
    let library = Submenu::with_id(app, "library", "Launch", false)?;
    let menu = Menu::with_items(
        app,
        &[
            &line,
            &PredefinedMenuItem::separator(app)?,
            &library,
            &MenuItem::with_id(app, "open", "Open OpenLoop", true, None::<&str>)?,
            &MenuItem::with_id(app, "restart", "Restart openloopd…", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit OpenLoop", true, None::<&str>)?,
        ],
    )?;
    let tray = TrayIconBuilder::with_id("openloop")
        .icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .icon_as_template(true)
        .tooltip("OpenLoop")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => crate::show_window(app),
            // The window asks first: a restart drops the headset's link for a moment.
            "restart" => {
                crate::show_window(app);
                let _ = app.emit_to("main", "ask-restart", ());
            }
            "quit" => app.exit(0),
            other => {
                if let Some(id) = other.strip_prefix(LAUNCH) {
                    launch(id.to_owned());
                }
            }
        })
        .build(app)?;

    let app = app.clone();
    thread::Builder::new()
        .name("tray status".into())
        .spawn(move || {
            let mut shown = String::new();
            let mut listed = None;
            loop {
                let status = match control::call(&Request::Status) {
                    Ok(Response::Status(status)) => Ok(*status),
                    Ok(_) => Err(CallError::TimedOut),
                    Err(e) => Err(e),
                };
                let text = describe(&status);
                if text != shown {
                    let _ = line.set_text(&text);
                    let _ = tray.set_tooltip(Some(format!("OpenLoop: {text}")));
                    shown = text;
                }
                let items = launch_items(&status);
                if listed.as_ref() != Some(&items) {
                    let _ = fill(&app, &library, &items);
                    listed = Some(items);
                }
                thread::sleep(POLL);
            }
        })?;
    Ok(())
}

/// One launch item: its menu id, its text, and whether it can be chosen.
type LaunchItem = (String, String, bool);

/// The library as the tray's Launch menu lists it; `None` while openloopd does not answer.
fn launch_items(status: &Result<Status, CallError>) -> Option<Vec<LaunchItem>> {
    let status = status.as_ref().ok()?;
    Some(
        status
            .apps
            .iter()
            .map(|entry| {
                let text = if entry.running {
                    format!("{} (running)", entry.app.name)
                } else {
                    entry.app.name.clone()
                };
                (format!("{LAUNCH}{}", entry.app.id), text, !entry.running)
            })
            .collect(),
    )
}

fn fill(
    app: &AppHandle,
    library: &Submenu<tauri::Wry>,
    items: &Option<Vec<LaunchItem>>,
) -> tauri::Result<()> {
    for item in library.items()? {
        library.remove(&item)?;
    }
    library.set_enabled(items.is_some())?;
    match items.as_deref() {
        Some([]) => library.append(&MenuItem::new(
            app,
            "No apps in the library",
            false,
            None::<&str>,
        )?),
        Some(items) => items.iter().try_for_each(|(id, text, enabled)| {
            library.append(&MenuItem::with_id(app, id, text, *enabled, None::<&str>)?)
        }),
        None => Ok(()),
    }
}

/// Starts app `id` off the main thread; how it went shows in the window (`AppEntry::last_error`).
fn launch(id: String) {
    let _ = thread::Builder::new()
        .name("tray launch".into())
        .spawn(move || control::call(&Request::LaunchApp { id }));
}

/// The tray's one-line summary.
fn describe(status: &Result<Status, CallError>) -> String {
    let status = match status {
        Ok(status) => status,
        Err(CallError::NotRunning { .. }) => return "openloopd is not running".into(),
        Err(_) => return "openloopd does not answer".into(),
    };
    let linked_model = status
        .headsets
        .iter()
        .find(|h| h.linked)
        .and_then(|h| h.model.clone());
    if let Some(link) = &status.link {
        let name = linked_model
            .or_else(|| link.profile.as_ref().map(|p| p.name.clone()))
            .unwrap_or_else(|| "Headset".into());
        let route = match link.route {
            Route::Adb => "adb",
            Route::UsbNetwork => "USB networking",
            Route::Wifi => "Wi-Fi",
        };
        return format!("{name} linked over {route}");
    }
    if status
        .headsets
        .iter()
        .any(|h| h.adb_state.as_deref() == Some("unauthorized"))
    {
        return "Headset waiting for USB debugging approval".into();
    }
    match status.headsets.first() {
        Some(headset) => format!(
            "{} connected, not linked",
            headset.model.as_deref().unwrap_or("Headset")
        ),
        None => "No headset".into(),
    }
}

#[cfg(test)]
mod tests {
    use openloop_control::{
        AppEntry, Audio, AudioSource, Headset, Launch, Link, Permission, RegisteredApp, Settings,
    };

    use super::*;

    fn status(headsets: Vec<Headset>, link: Option<Link>) -> Status {
        Status {
            protocol: openloop_control::PROTOCOL,
            version: "0.1.0".into(),
            pid: 1,
            started_ms: 0,
            running: Settings::default(),
            saved: Settings::default(),
            headsets,
            link,
            sessions: Vec::new(),
            audio: Audio {
                source: AudioSource::Tap,
                play_on_mac: false,
                permission: Permission::Unknown,
                notes: Vec::new(),
            },
            adb_available: true,
            apps: Vec::new(),
        }
    }

    #[test]
    fn the_line_names_the_route_of_the_linked_headset() {
        let quest = Headset {
            model: Some("Quest 3".into()),
            linked: true,
            ..Headset::default()
        };
        let link = Link {
            route: Route::UsbNetwork,
            since_ms: 0,
            greeted: false,
            tracking: false,
            synced: false,
            profile: None,
            video_size: None,
        };
        assert_eq!(
            describe(&Ok(status(vec![quest], Some(link)))),
            "Quest 3 linked over USB networking"
        );
    }

    #[test]
    fn the_launch_menu_lists_the_library_and_greys_out_running_apps() {
        let entry = |id: &str, running| AppEntry {
            app: RegisteredApp {
                id: id.into(),
                name: id.to_uppercase(),
                launch: Launch::Bundle {
                    path: "/Applications/X.app".into(),
                    args: Vec::new(),
                },
                icon: None,
                openloop_runtime: true,
            },
            running,
            pid: None,
            started_ms: None,
            in_front: false,
            last_error: None,
        };
        let mut library = status(Vec::new(), None);
        library.apps = vec![entry("kenbu", true), entry("hello", false)];
        assert_eq!(
            launch_items(&Ok(library)),
            Some(vec![
                ("launch:kenbu".into(), "KENBU (running)".into(), false),
                ("launch:hello".into(), "HELLO".into(), true),
            ])
        );
        assert_eq!(launch_items(&Err(CallError::TimedOut)), None);
    }

    #[test]
    fn the_line_explains_a_headset_that_is_not_linked() {
        let waiting = Headset {
            adb_state: Some("unauthorized".into()),
            ..Headset::default()
        };
        assert_eq!(
            describe(&Ok(status(vec![waiting], None))),
            "Headset waiting for USB debugging approval"
        );
        assert_eq!(describe(&Ok(status(Vec::new(), None))), "No headset");
        assert_eq!(
            describe(&Err(CallError::NotRunning {
                socket: String::new()
            })),
            "openloopd is not running"
        );
    }
}
