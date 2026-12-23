//! Checks access tokens of an OpenID Connect provider against the keys it publishes.

use std::time::{Duration, Instant};

use app::{Error, Identity, Subject};
use jsonwebtoken::jwk::{Jwk, JwkSet, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::Client;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::sync::{Mutex, RwLock};

/// Unknown key ids come from anyone, so they may not cause more requests than this.
const PAUSE: Duration = Duration::from_secs(30);
/// A key the provider withdrew stops working after this.
const FRESH: Duration = Duration::from_secs(3600);

pub struct OidcIdentity {
    issuer: String,
    client: Client,
    validation: Validation,
    keys: RwLock<Vec<(String, DecodingKey)>>,
    /// The last attempt and the last success. Held while asking, so only one request runs.
    asked: Mutex<(Option<Instant>, Option<Instant>)>,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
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
        Ok(Self { issuer, client: client.map_err(|_| "no connection possible")?, validation, keys: RwLock::default(), asked: Mutex::default() })
    }

    async fn key(&self, id: &str) -> Result<DecodingKey, Error> {
        let known = || async { self.keys.read().await.iter().find(|(known, _)| known == id).map(|(_, key)| key.clone()) };
        let mut asked = self.asked.lock().await;
        let old = asked.1.is_none_or(|at| at.elapsed() > FRESH);
        let found = known().await;
        if found.is_some() && !old {
            return found.ok_or(Error::Unauthenticated);
        }
        if asked.0.is_none_or(|at| at.elapsed() > PAUSE) {
            asked.0 = Some(Instant::now());
            match self.fetch().await {
                Some(keys) => {
                    *self.keys.write().await = keys;
                    asked.1 = Some(Instant::now());
                }
                None => tracing::warn!("the keys of the sign-in service could not be loaded"),
            }
        }
        // While the provider is down, the keys from before still count.
        match known().await {
            Some(key) => Ok(key),
            None if asked.1.is_none_or(|at| at.elapsed() > FRESH) => Err(Error::Identity),
            None => Err(Error::Unauthenticated),
        }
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
    async fn verify(&self, token: &str) -> Result<Subject, Error> {
        let header = decode_header(token).map_err(|_| Error::Unauthenticated)?;
        if header.alg != Algorithm::RS256 {
            return Err(Error::Unauthenticated);
        }
        let key = self.key(&header.kid.ok_or(Error::Unauthenticated)?).await?;
        let subject = decode::<Claims>(token, &key, &self.validation).map_err(|_| Error::Unauthenticated)?.claims.sub;
        if subject.is_empty() { Err(Error::Unauthenticated) } else { Ok(Subject { issuer: self.issuer.clone(), subject }) }
    }
}
