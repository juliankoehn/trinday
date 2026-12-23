//! Updates of the installed app: fetched in the background, installed when the user agrees.

use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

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
        && versions(&app, &ready).ready.as_ref() != Some(&update.version)
    {
        // The limit from above does not apply here. Without one a dead connection would block every later attempt.
        update.timeout = Some(Duration::from_secs(1800));
        let package = update.download(|_, _| {}, || {}).await.map_err(|_| "unavailable")?;
        *ready.0.lock().unwrap() = Some((update, package));
    }
    Ok(versions(&app, &ready))
}

/// Asks for the password of the system, installs and starts anew.
#[tauri::command]
pub async fn install_update(app: AppHandle, ready: State<'_, Ready>) -> Result<(), &'static str> {
    let Some((update, package)) = ready.0.lock().unwrap().clone() else { return Err("failed") };
    update.verify(&package).map_err(|_| "failed")?;
    tauri::async_runtime::spawn_blocking(move || install(&package)).await.map_err(|_| "failed")??;
    app.request_restart();
    Ok(())
}

/// The updater itself would ask for the password in a window of its own when the user closes the one of the system.
fn install(package: &[u8]) -> Result<(), &'static str> {
    let folder = tempfile::Builder::new().prefix("trinday-update").tempdir().map_err(|_| "failed")?;
    let file = folder.path().join("trinday.deb");
    std::fs::write(&file, package).map_err(|_| "failed")?;
    let done = Command::new("pkexec").args(["/usr/bin/apt-get", "install", "-y", "-q"]).arg(&file).status().map_err(|_| "failed")?;
    outcome(done.code())
}

/// pkexec returns 126 when the user closes the window for the password.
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
    fn closing_the_password_window_is_no_failure() {
        assert_eq!([Some(0), Some(126), Some(127), Some(100), None].map(super::outcome), [Ok(()), Err("cancelled"), Err("failed"), Err("failed"), Err("failed")]);
    }
}
