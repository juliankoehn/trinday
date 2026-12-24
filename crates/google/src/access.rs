//! Access tokens. They live an hour and only in memory; the refresh token takes the place of a password.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::sync::{Credential, Fault};
use oauth::{Pages, ProviderConfig, Secret, SignInError, refresh};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

/// Events, and the names of the calendars. Nothing else.
pub const SCOPES: [&str; 2] = ["https://www.googleapis.com/auth/calendar.events", "https://www.googleapis.com/auth/calendar.calendarlist.readonly"];
/// A request must not start with a token that ends on its way.
const SPARE: Duration = Duration::from_secs(120);

/// What Google gave this app, and where Google is.
#[derive(Clone)]
pub struct Keys {
    pub client_id: String,
    pub client_secret: Secret,
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: String,
    pub api: String,
}

impl Keys {
    pub fn new(client_id: String, client_secret: String) -> Self {
        Self {
            client_id,
            client_secret: Secret::new(client_secret),
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            revoke_url: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://www.googleapis.com/calendar/v3".into(),
        }
    }

    pub fn config(&self) -> ProviderConfig {
        ProviderConfig {
            auth_url: self.auth_url.clone(),
            token_url: self.token_url.clone(),
            client_id: self.client_id.clone(),
            client_secret: Some(self.client_secret.clone()),
            scopes: SCOPES.map(Into::into).into(),
            // Google gives a refresh token only for a new consent.
            extra: vec![("access_type".into(), "offline".into()), ("prompt".into(), "consent select_account".into())],
            ports: vec![],
            timeout: Duration::ZERO,
            pages: Pages { title: String::new(), done: String::new(), cancelled: String::new() },
        }
    }
}

type Kept = Arc<Mutex<Option<(Secret, Instant)>>>;

pub(crate) struct Access {
    keys: Keys,
    /// By the digest of the refresh token. Each has its own lock, so one account asks once and holds up no other.
    tokens: Mutex<HashMap<[u8; 32], Kept>>,
}

impl Access {
    pub fn new(keys: Keys) -> Self {
        Self { keys, tokens: Mutex::default() }
    }

    /// `fresh` when the last one did not work.
    pub async fn token(&self, credential: &Credential, fresh: bool) -> Result<Secret, Fault> {
        let key: [u8; 32] = Sha256::digest(credential.password.expose()).into();
        let kept = {
            let mut tokens = self.tokens.lock().await;
            if tokens.len() > 10_000 {
                tokens.clear();
            }
            tokens.entry(key).or_default().clone()
        };
        let mut kept = kept.lock().await;
        if let Some((token, end)) = kept.as_ref().filter(|(_, end)| !fresh && *end > Instant::now()) {
            let _ = end;
            return Ok(token.clone());
        }
        let tokens = refresh(&self.keys.config(), &Secret::new(credential.password.expose())).await.map_err(|error| match error {
            SignInError::InvalidGrant => Fault::SignIn,
            _ => Fault::Later(None),
        })?;
        let life = Duration::from_secs(tokens.expires_in.unwrap_or(3600)).saturating_sub(SPARE);
        *kept = Some((tokens.access.clone(), Instant::now() + life));
        Ok(tokens.access)
    }

    pub async fn revoke(&self, credential: &Credential) -> Result<(), Fault> {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_| Fault::Later(None))?;
        let answer = client.post(&self.keys.revoke_url).form(&[("token", credential.password.expose())]).send().await.map_err(|_| Fault::Later(None))?;
        // One that is no longer known needs no revoking.
        if answer.status().is_success() || answer.status() == 400 { Ok(()) } else { Err(Fault::Later(None)) }
    }
}
