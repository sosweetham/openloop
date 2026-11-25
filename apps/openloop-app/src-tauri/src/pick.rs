//! The open panels the library's form uses, and the save panels for telemetry exports and bug
//! reports. They run here rather than through the dialog plugin's own commands, so the window is
//! granted no file access of its own: it gets back the one path the person chose, and openloopd
//! writes it.

use std::path::PathBuf;

use serde::Deserialize;
use tauri::WebviewWindow;
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

/// What the panel lets the person choose.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    /// A macOS app bundle (`.app`), which the panel treats as one file.
    Bundle,
    /// Any file: a program or a script.
    Program,
    /// A working folder.
    Folder,
    /// An icon image.
    Image,
}

const IMAGE_TYPES: [&str; 4] = ["png", "jpg", "jpeg", "icns"];

/// Shows an open panel on `window`; the chosen path, or `None` when the person cancelled.
/// `from` is where the panel starts.
#[tauri::command]
pub async fn pick_path(
    window: WebviewWindow,
    pick: Pick,
    from: Option<PathBuf>,
) -> Result<Option<String>, String> {
    let mut panel = window.dialog().file().set_parent(&window);
    let start = from
        .as_deref()
        .and_then(start_folder)
        .or_else(|| match pick {
            Pick::Bundle => Some(PathBuf::from("/Applications")),
            _ => None,
        });
    if let Some(dir) = start {
        panel = panel.set_directory(dir);
    }
    // The blocking calls wait on the main thread's event loop, so they must not run on it.
    let chosen = tauri::async_runtime::spawn_blocking(move || show(panel, pick))
        .await
        .map_err(|e| e.to_string())?;
    chosen
        .map(|path| path.into_path().map(|p| p.display().to_string()))
        .transpose()
        .map_err(|e| e.to_string())
}

fn show<R: tauri::Runtime>(
    panel: FileDialogBuilder<R>,
    pick: Pick,
) -> Option<tauri_plugin_dialog::FilePath> {
    match pick {
        Pick::Bundle => panel
            .set_title("Choose an app")
            .add_filter("App", &["app"])
            .blocking_pick_file(),
        Pick::Program => panel
            .set_title("Choose a program or script")
            .blocking_pick_file(),
        Pick::Folder => panel
            .set_title("Choose the working folder")
            .set_can_create_directories(true)
            .blocking_pick_folder(),
        Pick::Image => panel
            .set_title("Choose an icon")
            .add_filter("Image", &IMAGE_TYPES)
            .blocking_pick_file(),
    }
}

/// What a save panel is for.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Save {
    /// Telemetry as CSV.
    Csv,
    /// Telemetry as JSON.
    Json,
    /// A bug report bundle (`.tar.gz`).
    Report,
}

impl Save {
    /// The name the panel suggests; `date` is the window's local date, used only when it is
    /// digits and dashes.
    fn default_name(self, date: &str) -> String {
        let (stem, extension) = match self {
            Save::Csv => ("openloop-telemetry", "csv"),
            Save::Json => ("openloop-telemetry", "json"),
            Save::Report => ("openloop-report", "tar.gz"),
        };
        let dated = !date.is_empty()
            && date.len() <= 20
            && date.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        if dated {
            format!("{stem}-{date}.{extension}")
        } else {
            format!("{stem}.{extension}")
        }
    }
}

/// Shows a save panel on `window`; the chosen path, or `None` when the person cancelled.
#[tauri::command]
pub async fn save_path(
    window: WebviewWindow,
    save: Save,
    date: String,
) -> Result<Option<String>, String> {
    let panel = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_can_create_directories(true)
        .set_file_name(save.default_name(&date));
    let panel = match save {
        Save::Csv => panel
            .set_title("Export telemetry as CSV")
            .add_filter("CSV", &["csv"]),
        Save::Json => panel
            .set_title("Export telemetry as JSON")
            .add_filter("JSON", &["json"]),
        // A filter cannot name a double extension; openloopd refuses any other name.
        Save::Report => panel.set_title("Save a bug report"),
    };
    let chosen = tauri::async_runtime::spawn_blocking(move || panel.blocking_save_file())
        .await
        .map_err(|e| e.to_string())?;
    chosen
        .map(|path| path.into_path().map(|p| p.display().to_string()))
        .transpose()
        .map_err(|e| e.to_string())
}

/// The folder a panel opened for `path` starts in: the path itself when it is a folder that
/// is not a bundle, else the folder that holds it.
fn start_folder(path: &std::path::Path) -> Option<PathBuf> {
    let is_bundle = path.extension().is_some_and(|e| e == "app");
    if path.is_dir() && !is_bundle {
        return Some(path.to_path_buf());
    }
    path.parent()
        .filter(|p| p.is_dir())
        .map(std::path::Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_starts_beside_a_chosen_file_or_bundle_and_inside_a_folder() {
        let dir = std::env::temp_dir();
        assert_eq!(start_folder(&dir), Some(dir.clone()));
        assert_eq!(start_folder(&dir.join("nothing.sh")), Some(dir.clone()));
        assert_eq!(start_folder(&dir.join("Nothing.app")), Some(dir));
        assert_eq!(start_folder(std::path::Path::new("relative")), None);
    }

    #[test]
    fn a_save_panel_suggests_a_dated_name_with_the_format_s_extension() {
        assert_eq!(
            Save::Csv.default_name("2026-11-23"),
            "openloop-telemetry-2026-11-23.csv"
        );
        assert_eq!(
            Save::Report.default_name("2026-11-23"),
            "openloop-report-2026-11-23.tar.gz"
        );
        assert_eq!(
            Save::Json.default_name("../etc/x"),
            "openloop-telemetry.json"
        );
    }
}
