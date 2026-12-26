//! Updates of the installed app: fetched in the background, installed when the user agrees.

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Only packages of the project itself. One for another server would be replaced by one for ours.
pub const ON: bool = option_env!("TRINDAY_UPDATES").is_some();

/// The newest package, already checked against our key.
#[derive(Default)]
pub struct Ready(Mutex<Option<(Update, Vec<u8>)>>);

#[derive(Serialize)]
pub struct Versions {
    current: String,
    /// Can be installed now.
    ready: Option<String>,
}

/// The end of the first night after a release, in seconds. The server takes a new version between one and three UTC (deploy/image/ops/update), and the app must not be ahead of it.
fn server_has_it(released: i64) -> i64 {
    const DAY: i64 = 86_400;
    const THREE: i64 = 3 * 3_600;
    ((released - THREE).div_euclid(DAY) + 1) * DAY + THREE
}

fn versions(app: &AppHandle, ready: &Ready) -> Versions {
    Versions { current: app.package_info().version.to_string(), ready: ready.0.lock().unwrap().as_ref().map(|(update, _)| update.version.clone()) }
}

#[tauri::command]
pub fn updates() -> bool {
    ON
}

/// Looks for a newer version and fetches it.
#[tauri::command]
pub async fn fetch_update(app: AppHandle, ready: State<'_, Ready>) -> Result<Versions, &'static str> {
    if !ON {
        return Err("off");
    }
    let updater = app.updater_builder().timeout(Duration::from_secs(30)).build().map_err(|_| "failed")?;
    if let Some(mut update) = updater.check().await.map_err(|_| "unavailable")?
        && update.date.is_none_or(|date| UNIX_EPOCH + Duration::from_secs(server_has_it(date.unix_timestamp()).max(0) as u64) <= SystemTime::now())
        && versions(&app, &ready).ready.as_ref() != Some(&update.version)
    {
        // The limit from above does not apply here. Without one a dead connection would block every later attempt.
        update.timeout = Some(Duration::from_secs(1800));
        let package = update.download(|_, _| {}, || {}).await.map_err(|_| "unavailable")?;
        *ready.0.lock().unwrap() = Some((update, package));
    }
    Ok(versions(&app, &ready))
}

/// Asks for the password of the system where it is needed, installs and starts anew.
#[tauri::command]
pub async fn install_update(app: AppHandle, ready: State<'_, Ready>) -> Result<(), &'static str> {
    let Some((update, package)) = ready.0.lock().unwrap().clone() else { return Err("failed") };
    update.verify(&package).map_err(|_| "failed")?;
    tauri::async_runtime::spawn_blocking(move || install(&update, &package)).await.map_err(|_| "failed")??;
    app.request_restart();
    Ok(())
}

/// Puts the new app in the place of the old one. macOS asks for the password only if the user may not write there.
#[cfg(target_os = "macos")]
fn install(update: &Update, package: &[u8]) -> Result<(), &'static str> {
    use tauri_plugin_updater::Error;
    update.install(package).map_err(|error| match error {
        Error::Io(error) if error.kind() == std::io::ErrorKind::PermissionDenied => "cancelled",
        _ => "failed",
    })
}

/// The updater itself would ask for the password in a window of its own when the user closes the one of the system.
#[cfg(target_os = "linux")]
fn install(_: &Update, package: &[u8]) -> Result<(), &'static str> {
    let folder = tempfile::Builder::new().prefix("trinday-update").tempdir().map_err(|_| "failed")?;
    let file = folder.path().join("trinday.deb");
    std::fs::write(&file, package).map_err(|_| "failed")?;
    let done = std::process::Command::new("pkexec").args(["/usr/bin/apt-get", "install", "-y", "-q"]).arg(&file).status().map_err(|_| "failed")?;
    outcome(done.code())
}

/// pkexec returns 126 when the user closes the window for the password.
#[cfg(target_os = "linux")]
fn outcome(code: Option<i32>) -> Result<(), &'static str> {
    match code {
        Some(0) => Ok(()),
        Some(126) => Err("cancelled"),
        _ => Err("failed"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_app_waits_for_the_night_of_the_server() {
        let at = |day: i64, hour: i64| day * 86_400 + hour * 3_600;
        assert_eq!([at(5, 2), at(5, 3), at(5, 14), at(6, 0)].map(super::server_has_it), [at(5, 3), at(6, 3), at(6, 3), at(6, 3)]);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn closing_the_password_window_is_no_failure() {
        assert_eq!([Some(0), Some(126), Some(127), Some(100), None].map(super::outcome), [Ok(()), Err("cancelled"), Err("failed"), Err("failed"), Err("failed")]);
    }
}
