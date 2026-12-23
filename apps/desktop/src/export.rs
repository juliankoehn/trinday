//! Saves the user's data where they find it. The web view names the files, never the place.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Deserialize;
use tauri::{AppHandle, Manager, State};

#[derive(Deserialize)]
pub struct File {
    name: String,
    text: String,
}

/// The folder of the latest export.
#[derive(Default)]
pub struct Latest(Mutex<Option<PathBuf>>);

#[tauri::command]
pub async fn export(app: AppHandle, latest: State<'_, Latest>, folder: String, files: Vec<File>) -> Result<(), &'static str> {
    let place = app.path().download_dir().ok().filter(|dir| dir.is_dir()).or_else(|| app.path().home_dir().ok()).ok_or("no folder")?;
    let saved = tauri::async_runtime::spawn_blocking(move || save(&place, &folder, &files)).await.ok().and_then(Result::ok);
    *latest.0.lock().unwrap() = Some(saved.ok_or("not saved")?);
    Ok(())
}

#[tauri::command]
pub fn show_export(latest: State<'_, Latest>) -> Result<(), String> {
    let folder = latest.0.lock().unwrap().clone().ok_or("no export")?;
    crate::browse(folder.to_str().ok_or("no folder")?)
}

fn plain(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && !name.starts_with('.') && !name.contains(['/', '\0'])
}

/// Only for the user's eyes, complete or not there at all, and never over something else.
fn save(place: &Path, folder: &str, files: &[File]) -> io::Result<PathBuf> {
    if !plain(folder) || !files.iter().all(|file| plain(&file.name)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut dir = place.join(folder);
    let mut count = 1;
    while let Err(error) = DirBuilder::new().mode(0o700).create(&dir) {
        if error.kind() != io::ErrorKind::AlreadyExists || count == 1000 {
            return Err(error);
        }
        count += 1;
        dir = place.join(format!("{folder} ({count})"));
    }
    let write = |file: &File| {
        let mut out = OpenOptions::new().write(true).create_new(true).mode(0o600).open(dir.join(&file.name))?;
        out.write_all(file.text.as_bytes())?;
        out.sync_all()
    };
    if let Err(error) = files.iter().try_for_each(write) {
        let _ = fs::remove_dir_all(&dir);
        return Err(error);
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn file(name: &str) -> File {
        File { name: name.into(), text: "x".into() }
    }

    #[test]
    fn exports_are_private_complete_and_never_overwrite() {
        let place = std::env::temp_dir().join(format!("calendar-export-{}", std::process::id()));
        fs::create_dir(&place).unwrap();
        let one = save(&place, "Kalender", &[file("a.ics")]).unwrap();
        let two = save(&place, "Kalender", &[file("a.ics")]).unwrap();
        assert_eq!((one.file_name().unwrap(), two.file_name().unwrap()), ("Kalender".as_ref(), "Kalender (2)".as_ref()));
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&one), mode(&one.join("a.ics"))), (0o700, 0o600));
        // The second file cannot be written, so nothing stays.
        assert!(save(&place, "Half", &[file("a"), file("a")]).is_err());
        assert!(!place.join("Half").exists());
        for bad in ["", "..", "../x", "/etc/x", ".bashrc"] {
            assert!(save(&place, bad, &[]).is_err() && save(&place, "Bad", &[file(bad)]).is_err());
        }
        assert!(!place.join("Bad").exists());
        fs::remove_dir_all(&place).unwrap();
    }
}
