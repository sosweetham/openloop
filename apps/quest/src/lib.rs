//! OpenLoop's headset client for Meta Quest. See `docs/ARCHITECTURE.md` § Quest client. Only
//! `route`, `caption_image`, `choices`, `debug`, `hall`, `hdr`, `hdr10plus`, `hold`, `library`,
//! `macs`, `media`, `menu`, `nal`, `pictures`, `pointer`, `refresh`, `scope`, `screen`, `stats`
//! and `ui` build off Android, so their tests run on the host.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

#[cfg(target_os = "android")]
mod aaudio;
#[cfg(target_os = "android")]
mod audio;
mod caption_image;
mod choices;
#[cfg(target_os = "android")]
mod cinema;
mod debug;
#[cfg(target_os = "android")]
mod decoder;
#[cfg(target_os = "android")]
mod device;
#[cfg(target_os = "android")]
mod egl;
#[cfg(target_os = "android")]
mod gpu;
mod hall;
mod hdr;
mod hdr10plus;
#[cfg(target_os = "android")]
mod headset;
mod hold;
mod library;
mod macs;
mod media;
mod menu;
#[cfg(target_os = "android")]
mod movie;
#[cfg(target_os = "android")]
mod multicast;
mod nal;
#[cfg(target_os = "android")]
mod net;
#[cfg(target_os = "android")]
mod panel;
#[cfg(target_os = "android")]
mod passthrough;
mod pictures;
mod pointer;
mod refresh;
#[cfg(target_os = "android")]
mod render;
mod route;
mod scope;
mod screen;
mod stats;
#[cfg(target_os = "android")]
mod theatre;
mod ui;
#[cfg(target_os = "android")]
mod usbnet;
#[cfg(target_os = "android")]
mod video;
#[cfg(target_os = "android")]
mod visualizer;

#[cfg(target_os = "android")]
use std::error::Error;
#[cfg(target_os = "android")]
use std::time::Duration;

#[cfg(target_os = "android")]
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("OpenLoop"),
    );
    if let Err(e) = run(&app) {
        log::error!("{e}");
    }
}

#[cfg(target_os = "android")]
fn run(app: &AndroidApp) -> Result<(), Box<dyn Error>> {
    let mut headset = headset::Headset::new(app.activity_as_ptr(), app.internal_data_path())?;
    let mut destroyed = false;
    while !destroyed {
        let timeout = if headset.is_running() {
            Duration::ZERO
        } else {
            Duration::from_millis(100)
        };
        app.poll_events(Some(timeout), |event| {
            if let PollEvent::Main(MainEvent::Destroy) = event {
                destroyed = true;
            }
        });
        // NativeActivity must acknowledge every input event or Android declares the app
        // unresponsive; VR input arrives through OpenXR instead.
        if let Ok(mut inputs) = app.input_events_iter() {
            while inputs.next(|_| InputStatus::Unhandled) {}
        }
        if !headset.poll()? {
            break;
        }
        if headset.is_running() {
            headset.frame()?;
        }
    }
    Ok(())
}
