//! Secrets in the system keyring, never in files.

use anyhow::{Context, bail};
use keyring::{Entry, Error};

use crate::sign_in::Secret;

const SERVICE: &str = "calendar-spike";
const NAMES: [&str; 8] = [
    "auth0-domain", "auth0-client-id", "google-client-id", "google-client-secret", "google-refresh",
    "icloud-user", "icloud-password", "test",
];

fn entry(name: &str) -> anyhow::Result<Entry> {
    if !NAMES.contains(&name) {
        bail!("unknown secret name: {name}");
    }
    Entry::new(SERVICE, name).context("keyring is not available")
}

pub fn put(name: &str, value: &Secret) -> anyhow::Result<()> {
    entry(name)?.set_password(value.expose()).context("could not write to the keyring")
}

pub fn get(name: &str) -> anyhow::Result<Option<Secret>> {
    match entry(name)?.get_password() {
        Ok(value) => Ok(Some(Secret::new(value))),
        Err(Error::NoEntry) => Ok(None),
        Err(_) => bail!("could not read from the keyring"),
    }
}

/// Deletes everything this prototype stored.
pub fn clear() -> anyhow::Result<()> {
    for name in NAMES {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => {}
            Err(_) => bail!("could not delete from the keyring"),
        }
    }
    Ok(())
}

/// Reads from the keyring, or asks in the terminal without showing the input and stores the answer.
pub fn ask(name: &str, prompt: &str) -> anyhow::Result<Secret> {
    if let Some(value) = get(name)? {
        return Ok(value);
    }
    let value = Secret::new(rpassword::prompt_password(format!("{prompt}: "))?.trim());
    if value.expose().is_empty() {
        bail!("nothing entered");
    }
    put(name, &value)?;
    Ok(value)
}
