//! The window's commands: one control request each, run off the main thread because a call
//! blocks for up to `openloop_control::CALL_TIMEOUT`.

use std::io;
use std::path::PathBuf;

use base64::Engine;
use openloop_control::{
    self as ctl, ExportFormat, RegisteredApp, Request, Response, SeriesInfo, Settings, Status,
    TelemetryData, TelemetryUsage, TrackInfo,
};
use serde::Serialize;

/// Why a call failed, as the window tells them apart.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallError {
    /// Nothing listens on the socket: openloopd is not installed, stopped, or restarting.
    NotRunning { socket: String },
    /// openloopd took longer than `CALL_TIMEOUT` to answer.
    TimedOut,
    /// openloopd refused the request, or the answer was not the one asked for.
    Failed { message: String },
}

impl CallError {
    fn failed(message: impl ToString) -> CallError {
        CallError::Failed {
            message: message.to_string(),
        }
    }
}

pub fn call(request: &Request) -> Result<Response, CallError> {
    match ctl::call(request) {
        Ok(Response::Error { message }) => Err(CallError::Failed { message }),
        Ok(response) => Ok(response),
        Err(e) => Err(classify(&e)),
    }
}

fn classify(e: &io::Error) -> CallError {
    match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => CallError::NotRunning {
            socket: ctl::socket_path().display().to_string(),
        },
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => CallError::TimedOut,
        _ => CallError::failed(e),
    }
}

async fn call_off_main(request: Request) -> Result<Response, CallError> {
    tauri::async_runtime::spawn_blocking(move || call(&request))
        .await
        .map_err(CallError::failed)?
}

fn unexpected(response: Response) -> CallError {
    let kind = match response {
        Response::Status(_) => "status",
        Response::Icon { .. } => "icon",
        Response::Draft { .. } => "draft",
        Response::Applied { .. } => "applied",
        Response::Log { .. } => "log",
        Response::TelemetryCatalog { .. } => "telemetry_catalog",
        Response::Telemetry(_) => "telemetry",
        Response::TelemetryUsage(_) => "telemetry_usage",
        Response::Written { .. } => "written",
        Response::Done { .. } => "done",
        Response::Wifi { .. } => "wifi",
        Response::Error { .. } => "error",
    };
    CallError::failed(format!("openloopd answered with an unexpected `{kind}`"))
}

#[tauri::command]
pub async fn status() -> Result<Status, CallError> {
    match call_off_main(Request::Status).await? {
        Response::Status(status) if status.protocol == ctl::PROTOCOL => Ok(*status),
        Response::Status(status) => Err(CallError::failed(format!(
            "openloopd speaks control protocol {}, this app {}: update the one that is older",
            status.protocol,
            ctl::PROTOCOL
        ))),
        other => Err(unexpected(other)),
    }
}

/// Saves `settings`; true when some of them wait for a restart.
#[tauri::command]
pub async fn apply(settings: Settings) -> Result<bool, CallError> {
    match call_off_main(Request::Apply { settings }).await? {
        Response::Applied { restart_needed } => Ok(restart_needed),
        other => Err(unexpected(other)),
    }
}

#[tauri::command]
pub async fn restart() -> Result<String, CallError> {
    match call_off_main(Request::Restart).await {
        Ok(Response::Done { message }) => Ok(message),
        Ok(other) => Err(unexpected(other)),
        // openloopd may exit before its answer is written.
        Err(CallError::Failed { .. }) => Ok("openloopd is restarting".into()),
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn log(lines: u32) -> Result<Vec<String>, CallError> {
    match call_off_main(Request::Log { lines }).await? {
        Response::Log { lines } => Ok(lines),
        other => Err(unexpected(other)),
    }
}

#[tauri::command]
pub async fn audio_permission() -> Result<String, CallError> {
    done(call_off_main(Request::AudioPermission).await?)
}

#[tauri::command]
pub async fn audio_check() -> Result<String, CallError> {
    done(call_off_main(Request::AudioCheck).await?)
}

/// Adds `app` to the library, or replaces the registration with its id.
#[tauri::command]
pub async fn register_app(app: RegisteredApp) -> Result<String, CallError> {
    if !ctl::valid_app_id(&app.id) {
        return Err(CallError::failed(format!(
            "“{}” cannot name an app: use 1 to 64 lowercase letters, digits and dashes, not starting with a dash",
            app.id
        )));
    }
    done(call_off_main(Request::RegisterApp { app }).await?)
}

#[tauri::command]
pub async fn remove_app(id: String) -> Result<String, CallError> {
    done(call_off_main(Request::RemoveApp { id }).await?)
}

#[tauri::command]
pub async fn launch_app(id: String) -> Result<String, CallError> {
    done(call_off_main(Request::LaunchApp { id }).await?)
}

#[tauri::command]
pub async fn stop_app(id: String) -> Result<String, CallError> {
    done(call_off_main(Request::StopApp { id }).await?)
}

/// Stops the app running `session`, whether or not it is in the library or openloopd started it.
#[tauri::command]
pub async fn stop_session(session: u64) -> Result<String, CallError> {
    done(call_off_main(Request::StopSession { session }).await?)
}

/// An app's icon, ready for an `<img>`.
#[derive(Debug, Serialize)]
pub struct Icon {
    pub size: u16,
    /// A `data:image/png;base64,` URL: a fraction of the size of the pixels as a JSON array.
    pub url: String,
}

/// A registration filled in from the running app of OpenXR session `session`, for the form.
#[tauri::command]
pub async fn draft_app(session: u64) -> Result<ctl::RegisteredApp, CallError> {
    match call_off_main(Request::DraftApp { session }).await? {
        Response::Draft { app } => Ok(app),
        other => Err(unexpected(other)),
    }
}

#[tauri::command]
pub async fn app_icon(id: String) -> Result<Icon, CallError> {
    match call_off_main(Request::AppIcon { id }).await? {
        Response::Icon { size, rgba } => Ok(Icon {
            size,
            url: png_data_url(size, &rgba)?,
        }),
        other => Err(unexpected(other)),
    }
}

fn png_data_url(size: u16, rgba: &[u8]) -> Result<String, CallError> {
    let side = u32::from(size);
    if size == 0 || rgba.len() != side as usize * side as usize * 4 {
        return Err(CallError::failed(format!(
            "openloopd sent a {size} × {size} icon with {} bytes of pixels",
            rgba.len()
        )));
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(rgba))
        .map_err(CallError::failed)?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&png)
    ))
}

/// Every series openloopd records, and the tracks they are sampled on.
#[derive(Debug, Serialize)]
pub struct Catalog {
    pub tracks: Vec<TrackInfo>,
    pub series: Vec<SeriesInfo>,
}

#[tauri::command]
pub async fn telemetry_catalog() -> Result<Catalog, CallError> {
    match call_off_main(Request::TelemetryCatalog).await? {
        Response::TelemetryCatalog { tracks, series } => Ok(Catalog { tracks, series }),
        other => Err(unexpected(other)),
    }
}

/// The live window's rows after `since`, of `series` (all when `None`).
#[tauri::command]
pub async fn telemetry(
    since: Option<u64>,
    series: Option<Vec<String>>,
    max_points: u32,
) -> Result<TelemetryData, CallError> {
    let request = Request::Telemetry {
        since,
        series,
        max_points: max_points.min(ctl::MAX_POINTS),
    };
    match call_off_main(request).await? {
        Response::Telemetry(data) => Ok(*data),
        other => Err(unexpected(other)),
    }
}

#[tauri::command]
pub async fn telemetry_usage() -> Result<TelemetryUsage, CallError> {
    match call_off_main(Request::TelemetryUsage).await? {
        Response::TelemetryUsage(usage) => Ok(usage),
        other => Err(unexpected(other)),
    }
}

/// A file openloopd wrote.
#[derive(Debug, Serialize)]
pub struct Written {
    pub path: String,
    pub bytes: u64,
}

/// Writes the telemetry from `from_ms` to `to_ms` to `path`, which the person chose in a save
/// panel.
#[tauri::command]
pub async fn telemetry_export(
    from_ms: Option<u64>,
    to_ms: Option<u64>,
    format: ExportFormat,
    path: PathBuf,
    series: Option<Vec<String>>,
) -> Result<Written, CallError> {
    let request = Request::TelemetryExport {
        from_ms,
        to_ms,
        format,
        path,
        series,
    };
    written(call_off_main(request).await?)
}

/// A bug report bundle at `path`, which the person chose in a save panel.
#[tauri::command]
pub async fn telemetry_dump(
    from_ms: Option<u64>,
    to_ms: Option<u64>,
    path: PathBuf,
) -> Result<Written, CallError> {
    written(
        call_off_main(Request::TelemetryDump {
            from_ms,
            to_ms,
            path,
        })
        .await?,
    )
}

#[tauri::command]
pub async fn telemetry_clear() -> Result<String, CallError> {
    done(call_off_main(Request::TelemetryClear).await?)
}

fn written(response: Response) -> Result<Written, CallError> {
    match response {
        Response::Written { path, bytes } => Ok(Written {
            path: path.display().to_string(),
            bytes,
        }),
        other => Err(unexpected(other)),
    }
}

fn done(response: Response) -> Result<String, CallError> {
    match response {
        Response::Done { message } => Ok(message),
        other => Err(unexpected(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_dead_socket_means_openloopd_is_not_running() {
        for kind in [io::ErrorKind::NotFound, io::ErrorKind::ConnectionRefused] {
            assert!(matches!(
                classify(&io::Error::from(kind)),
                CallError::NotRunning { .. }
            ));
        }
        assert!(matches!(
            classify(&io::Error::from(io::ErrorKind::WouldBlock)),
            CallError::TimedOut
        ));
        assert!(matches!(
            classify(&io::Error::from(io::ErrorKind::InvalidData)),
            CallError::Failed { .. }
        ));
    }

    #[test]
    fn an_icon_becomes_a_png_data_url_and_a_short_one_is_refused() {
        let url = png_data_url(2, &[255; 16]).unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode(url.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert!(matches!(
            png_data_url(2, &[255; 15]),
            Err(CallError::Failed { .. })
        ));
        assert!(png_data_url(0, &[]).is_err());
    }

    #[test]
    fn errors_reach_the_window_tagged_by_kind() {
        let text = serde_json::to_string(&CallError::NotRunning {
            socket: "/tmp/control.sock".into(),
        })
        .unwrap();
        assert_eq!(
            text,
            r#"{"kind":"not_running","socket":"/tmp/control.sock"}"#
        );
    }
}
