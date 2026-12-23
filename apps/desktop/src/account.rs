//! Who uses the app. The web view asks for sign-in and sign-out and never sees a token.

use std::sync::Arc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use keyring::Entry;
use oauth::{Account, Pages, Provider, Secret, Session, SignInError, TokenError, Vault, VaultError};
use tauri::{AppHandle, State};

/// The system keyring.
pub struct Keyring;

fn entry() -> Result<Entry, VaultError> {
    Entry::new("calendar", "session").map_err(|_| VaultError)
}
impl Vault for Keyring {
    fn load(&self) -> Result<Option<Secret>, VaultError> {
        match entry()?.get_password() {
            Ok(value) => Ok(Some(Secret::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(VaultError),
        }
    }
    fn save(&self, value: &Secret) -> Result<(), VaultError> {
        entry()?.set_password(value.expose()).map_err(|_| VaultError)
    }
    fn clear(&self) -> Result<(), VaultError> {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(VaultError),
        }
    }
}

pub enum Auth {
    /// The fixed token of a server without a sign-in service.
    Development(Secret),
    Session(Arc<Session<Keyring>>),
}

impl Auth {
    pub fn from_env() -> Result<Self, String> {
        let read = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set, start with scripts/dev"));
        let Ok(issuer) = read("CALENDAR_ISSUER") else { return Ok(Self::Development(Secret::new(read("CALENDAR_DEV_TOKEN")?))) };
        let provider = Provider {
            issuer,
            client_id: read("CALENDAR_CLIENT_ID")?,
            audience: read("CALENDAR_AUDIENCE")?,
            // Registered with the provider, which does not accept just any port.
            ports: vec![51089, 51090, 51091],
            timeout: Duration::from_secs(900),
        };
        Ok(Self::Session(Arc::new(Session::new(provider, Keyring))))
    }
    pub async fn token(&self) -> Result<Secret, TokenError> {
        match self {
            Self::Development(token) => Ok(token.clone()),
            Self::Session(session) => session.token().await,
        }
    }
    pub async fn token_after(&self, refused: &Secret) -> Result<Secret, TokenError> {
        match self {
            Self::Development(_) => Err(TokenError::SignedOut),
            Self::Session(session) => session.token_after(refused).await,
        }
    }
}

#[tauri::command]
pub async fn account(auth: State<'_, Auth>) -> Result<Option<Account>, ()> {
    let Auth::Session(session) = &*auth else { return Ok(None) };
    Ok(session.account().await)
}

/// The picture as a data URL, so the web view itself never contacts anyone. Only Google's comes from a service the
/// user already chose; Auth0 names Gravatar for everyone else.
#[tauri::command]
pub async fn picture(auth: State<'_, Auth>) -> Result<Option<String>, ()> {
    const LIMIT: usize = 512 * 1024;
    let Auth::Session(session) = &*auth else { return Ok(None) };
    let load = async {
        let url = reqwest::Url::parse(&session.account().await?.picture?).ok()?;
        if url.scheme() != "https" || !url.host_str()?.ends_with(".googleusercontent.com") {
            return None;
        }
        let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().ok()?;
        let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
        let kind = response.headers().get("content-type")?.to_str().ok()?.to_owned();
        if !["image/jpeg", "image/png", "image/webp"].contains(&kind.as_str()) {
            return None;
        }
        let mut image = Vec::new();
        while let Some(part) = response.chunk().await.ok()? {
            image.extend_from_slice(&part);
            if image.len() > LIMIT {
                return None;
            }
        }
        Some(format!("data:{kind};base64,{}", STANDARD.encode(image)))
    };
    Ok(load.await)
}

/// Fails with a word the user interface knows.
#[tauri::command]
pub async fn sign_in(app: AppHandle, auth: State<'_, Auth>, pages: Pages) -> Result<Account, &'static str> {
    let Auth::Session(session) = &*auth else { return Err("failed") };
    let account = session.sign_in(pages, |url| drop(crate::browse(url))).await.map_err(|error| match error {
        SignInError::Cancelled => "cancelled",
        SignInError::Denied(_) => "denied",
        SignInError::Timeout => "timeout",
        SignInError::Network => "unavailable",
        SignInError::InvalidGrant | SignInError::PortsBusy(_) | SignInError::Token(_) => "failed",
    })?;
    crate::reveal(&app);
    Ok(account)
}

#[tauri::command]
pub fn cancel_sign_in(auth: State<'_, Auth>) {
    if let Auth::Session(session) = &*auth {
        session.cancel();
    }
}

#[tauri::command]
pub async fn sign_out(auth: State<'_, Auth>, gone: bool) -> Result<(), &'static str> {
    let Auth::Session(session) = &*auth else { return Err("failed") };
    if gone {
        session.drop_account().await;
        return Ok(());
    }
    session.sign_out().await.map_err(|_| "failed")
}
