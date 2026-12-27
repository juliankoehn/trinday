//! Access tokens. They live about an hour and only in memory; the refresh token takes the place of a password.
//! Microsoft gives out a new refresh token with each use, and the old one ends after 90 days.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as Plain, PoisonError};
use std::time::{Duration, Instant};

use app::sync::{Credential, Fault};
use domain::Text;
use oauth::{Pages, ProviderConfig, Secret, SignInError, refresh};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

/// Reading and changing calendars, and doing so while the user is away. Nothing else.
pub const SCOPES: [&str; 2] = ["https://graph.microsoft.com/Calendars.ReadWrite", "offline_access"];
/// A request must not start with a token that ends on its way.
const SPARE: Duration = Duration::from_secs(120);

/// What Microsoft gave this app, and where Microsoft is.
#[derive(Clone)]
pub struct Keys {
    pub client_id: String,
    pub client_secret: Secret,
    pub auth_url: String,
    pub token_url: String,
    pub api: String,
}

impl Keys {
    /// `tenant` is the directory whose accounts may connect, or `common` for all.
    pub fn new(client_id: String, client_secret: String, tenant: &str) -> Self {
        let site = format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0");
        Self {
            client_id,
            client_secret: Secret::new(client_secret),
            auth_url: format!("{site}/authorize"),
            token_url: format!("{site}/token"),
            api: "https://graph.microsoft.com/v1.0".into(),
        }
    }

    /// Where an administrator lets all of their organisation connect. Companies often ask for that first.
    /// Nobody else has to when only one directory may connect.
    pub fn approval(&self, back: &str) -> Option<String> {
        let site = ["common", "organizations"].iter().find_map(|all| self.auth_url.strip_suffix(&format!("/{all}/oauth2/v2.0/authorize")))?;
        let asked = [("client_id", self.client_id.as_str()), ("scope", &SCOPES.join(" ")), ("redirect_uri", back)];
        reqwest::Url::parse_with_params(&format!("{site}/organizations/v2.0/adminconsent"), asked).ok().map(Into::into)
    }

    pub fn config(&self) -> ProviderConfig {
        ProviderConfig {
            auth_url: self.auth_url.clone(),
            token_url: self.token_url.clone(),
            client_id: self.client_id.clone(),
            client_secret: Some(self.client_secret.clone()),
            scopes: SCOPES.map(Into::into).into(),
            extra: vec![("prompt".into(), "select_account".into())],
            ports: vec![],
            timeout: Duration::ZERO,
            pages: Pages { title: String::new(), done: String::new(), cancelled: String::new() },
        }
    }
}

type Digested = [u8; 32];
type Kept = Arc<Mutex<Option<(Secret, Instant)>>>;

fn digest(token: &str) -> Digested {
    Sha256::digest(token).into()
}

pub(crate) struct Access {
    keys: Keys,
    /// By the digest of the refresh token. Each has its own lock, so one account asks once and holds up no other.
    tokens: Mutex<HashMap<Digested, Kept>>,
    /// Refresh tokens that take the place of others, until someone stores them.
    renewed: Plain<HashMap<Digested, Text>>,
}

impl Access {
    pub fn new(keys: Keys) -> Self {
        Self { keys, tokens: Mutex::default(), renewed: Plain::default() }
    }

    /// `fresh` when the last one did not work.
    pub async fn token(&self, credential: &Credential, fresh: bool) -> Result<Secret, Fault> {
        let key = digest(credential.password.expose());
        let shared = {
            let mut tokens = self.tokens.lock().await;
            if tokens.len() > 10_000 {
                tokens.clear();
            }
            tokens.entry(key).or_default().clone()
        };
        let mut kept = shared.lock().await;
        if let Some((token, _)) = kept.as_ref().filter(|(_, end)| !fresh && *end > Instant::now()) {
            return Ok(token.clone());
        }
        let tokens = refresh(&self.keys.config(), &Secret::new(credential.password.expose())).await.map_err(|error| match error {
            SignInError::InvalidGrant => Fault::SignIn,
            _ => Fault::Later(None),
        })?;
        let life = Duration::from_secs(tokens.expires_in.unwrap_or(3600)).saturating_sub(SPARE);
        *kept = Some((tokens.access.clone(), Instant::now() + life));
        if let Some(next) = tokens.refresh.filter(|next| next.expose() != credential.password.expose()) {
            // Whoever comes with the new one goes on with the same access.
            self.tokens.lock().await.insert(digest(next.expose()), shared.clone());
            let mut renewed = self.renewed.lock().unwrap_or_else(PoisonError::into_inner);
            // The old ones work for months, so losing some is no harm.
            if renewed.len() > 10_000 {
                renewed.clear();
            }
            renewed.insert(key, next.expose().into());
        }
        Ok(tokens.access)
    }

    pub fn renewed(&self, credential: &Credential) -> Option<Text> {
        self.renewed.lock().unwrap_or_else(PoisonError::into_inner).remove(&digest(credential.password.expose()))
    }
}
