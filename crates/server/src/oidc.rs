//! Checks access tokens of an OpenID Connect provider against the keys it publishes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use app::{Error, Identity, Login, Subject};
use jsonwebtoken::jwk::{Jwk, JwkSet, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::Client;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::sync::{Mutex, RwLock};

use crate::FerrisKey;

/// Unknown key ids come from anyone, so they may not cause more requests than this.
const PAUSE: Duration = Duration::from_secs(30);
/// A key the provider withdrew stops working after this.
const FRESH: Duration = Duration::from_secs(3600);

pub struct OidcIdentity {
    issuer: String,
    validation: Validation,
    keys: Arc<Keys>,
    accounts: Option<FerrisKey>,
}

struct Keys {
    issuer: String,
    client: Client,
    /// With the time they came from the provider.
    known: RwLock<(Option<Instant>, Vec<(String, DecodingKey)>)>,
    /// The last attempt. Held while asking, so only one request runs.
    asked: Mutex<Option<Instant>>,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    iat: i64,
}
#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    jwks_uri: String,
}

impl OidcIdentity {
    /// `issuer` exactly as the provider writes it. The address must be encrypted unless it is on this computer.
    pub fn new(issuer: String, audience: &str) -> Result<Self, &'static str> {
        if !oauth::is_safe(&issuer) {
            return Err("the issuer needs https");
        }
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        validation.set_issuer(&[&issuer]);
        validation.set_audience(&[audience]);
        validation.validate_nbf = true;
        let client = Client::builder().timeout(Duration::from_secs(5)).redirect(reqwest::redirect::Policy::none()).build();
        let client = client.map_err(|_| "no connection possible")?;
        let keys = Keys { issuer: issuer.clone(), client, known: RwLock::default(), asked: Mutex::default() };
        Ok(Self { issuer, validation, keys: Arc::new(keys), accounts: None })
    }

    /// With this the sign-in goes too when someone deletes their account.
    pub fn deleting_with(self, accounts: FerrisKey) -> Self {
        Self { accounts: Some(accounts), ..self }
    }
}

impl Keys {
    async fn find(&self, id: &str) -> (Option<DecodingKey>, bool) {
        let known = self.known.read().await;
        let key = known.1.iter().find(|(known, _)| known == id).map(|(_, key)| key.clone());
        (key, known.0.is_some_and(|at| at.elapsed() <= FRESH))
    }

    /// A known key never waits for the provider, and while it is down the keys from before still count.
    async fn key(self: &Arc<Self>, id: &str) -> Result<DecodingKey, Error> {
        if let (Some(key), fresh) = self.find(id).await {
            if !fresh {
                let keys = self.clone();
                tokio::spawn(async move {
                    if let Ok(mut asked) = keys.asked.try_lock() {
                        keys.ask(&mut asked).await;
                    }
                });
            }
            return Ok(key);
        }
        let mut asked = self.asked.lock().await;
        if let (Some(key), _) = self.find(id).await {
            return Ok(key);
        }
        let current = self.ask(&mut asked).await;
        // Without a current answer nobody knows whether the key is new or made up.
        self.find(id).await.0.ok_or(if current { Error::Unauthenticated } else { Error::Identity })
    }

    /// Whether the provider answered just now.
    async fn ask(&self, asked: &mut Option<Instant>) -> bool {
        if asked.is_some_and(|at| at.elapsed() <= PAUSE) {
            return false;
        }
        *asked = Some(Instant::now());
        let Some(keys) = self.fetch().await else {
            tracing::warn!("the keys of the sign-in service could not be loaded");
            return false;
        };
        *self.known.write().await = (Some(Instant::now()), keys);
        true
    }

    async fn fetch(&self) -> Option<Vec<(String, DecodingKey)>> {
        let found: Discovery = self.get(&format!("{}/.well-known/openid-configuration", self.issuer.trim_end_matches('/'))).await?;
        if found.issuer != self.issuer || !oauth::is_safe(&found.jwks_uri) {
            return None;
        }
        let set: JwkSet = self.get(&found.jwks_uri).await?;
        let signs = |key: &Jwk| key.common.public_key_use.as_ref().is_none_or(|usage| *usage == PublicKeyUse::Signature);
        Some(set.keys.iter().filter(|key| signs(key)).filter_map(|key| Some((key.common.key_id.clone()?, DecodingKey::from_jwk(key).ok()?))).collect())
    }

    async fn get<T: DeserializeOwned>(&self, url: &str) -> Option<T> {
        self.client.get(url).send().await.ok()?.error_for_status().ok()?.json().await.ok()
    }
}

impl Identity for OidcIdentity {
    async fn verify(&self, token: &str) -> Result<Login, Error> {
        let header = decode_header(token).map_err(|_| Error::Unauthenticated)?;
        if header.alg != Algorithm::RS256 {
            return Err(Error::Unauthenticated);
        }
        let key = self.keys.key(&header.kid.ok_or(Error::Unauthenticated)?).await?;
        let Claims { sub: subject, iat: issued_at } = decode(token, &key, &self.validation).map_err(|_| Error::Unauthenticated)?.claims;
        if subject.is_empty() { Err(Error::Unauthenticated) } else { Ok(Login { subject: Subject { issuer: self.issuer.clone(), subject }, issued_at }) }
    }

    fn deletes(&self) -> bool {
        self.accounts.is_some()
    }

    async fn delete(&self, subject: &Subject) -> Result<(), Error> {
        let accounts = self.accounts.as_ref().filter(|_| subject.issuer == self.issuer).ok_or(Error::Identity)?;
        accounts.delete(&subject.subject).await
    }
}
