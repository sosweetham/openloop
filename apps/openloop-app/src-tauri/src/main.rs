//! The OpenLoop desktop app: openloopd's status and settings in a small window, and a tray icon
//! that stays when the window closes. It talks to openloopd only through the control API
//! (`openloop-control`; docs/ARCHITECTURE.md § Control API).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod control;
mod pick;
mod tray;

use tauri::{Manager, WindowEvent};

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            control::status,
            control::apply,
            control::restart,
            control::log,
            control::audio_permission,
            control::audio_check,
            control::register_app,
            control::remove_app,
            control::launch_app,
            control::stop_app,
            control::stop_session,
            control::app_icon,
            control::draft_app,
            control::telemetry_catalog,
            control::telemetry,
            control::telemetry_usage,
            control::telemetry_export,
            control::telemetry_clear,
            control::telemetry_dump,
            pick::pick_path,
            pick::save_path,
        ])
        .setup(|app| {
            tray::install(app.handle())?;
            show_window(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                // Back to the tray alone: no Dock icon or Cmd-Tab entry while nothing shows.
                #[cfg(target_os = "macos")]
                let _ = window
                    .app_handle()
                    .set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
        })
        .run(tauri::generate_context!())
        .expect("the OpenLoop app failed to start");
}

/// Brings the main window to the front, wherever the request came from. An accessory app
/// (`LSUIElement`) is never activated by macOS on its own, so its window would open behind the
/// app in front with no Dock icon or Cmd-Tab entry to reach it: while the window shows, the app
/// is a regular one, and it is activated.
pub fn show_window(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}
