//! Removes users at FerrisKey. The only part that knows more about it than OpenID Connect.

use std::fmt;
use std::time::Duration;

use app::Error;
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;

/// Needs a client whose service account may manage users and nothing else.
pub struct FerrisKey {
    realm: String,
    client: Client,
    id: String,
    secret: String,
}

impl fmt::Debug for FerrisKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FerrisKey")
    }
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

impl FerrisKey {
    /// `realm` is its address with the name of the realm. It can be another one than the issuer, because users are not managed from outside.
    pub fn new(realm: &str, id: String, secret: String) -> Result<Self, &'static str> {
        if !oauth::is_safe(realm) {
            return Err("the realm needs https");
        }
        let realm = realm.trim_end_matches('/').to_owned();
        // Both requests have to fit into the time the app waits for an answer.
        let client = Client::builder().timeout(Duration::from_secs(5)).redirect(reqwest::redirect::Policy::none()).build();
        Ok(Self { realm, client: client.map_err(|_| "no connection possible")?, id, secret })
    }

    pub async fn delete(&self, subject: &str) -> Result<(), Error> {
        let done = self.request(subject).await;
        if let Err(what) = done {
            tracing::warn!(what, "a sign-in could not be removed");
        }
        done.map_err(|_| Error::Identity)
    }

    async fn request(&self, subject: &str) -> Result<(), &'static str> {
        // These would name the list of all users.
        if ["", ".", ".."].contains(&subject) {
            return Err("no user");
        }
        let form = [("grant_type", "client_credentials"), ("client_id", &self.id), ("client_secret", &self.secret)];
        let answer = self.client.post(format!("{}/protocol/openid-connect/token", self.realm)).form(&form).send().await.map_err(|_| "not reachable")?;
        if !answer.status().is_success() {
            return Err("credentials refused");
        }
        let token: Token = answer.json().await.map_err(|_| "unexpected answer")?;
        let url = Url::parse(&format!("{}/users/{}", self.realm, segment(subject))).map_err(|_| "address")?;
        let answer = self.client.delete(url).bearer_auth(token.access_token).send().await.map_err(|_| "not reachable")?;
        match answer.status() {
            StatusCode::NO_CONTENT | StatusCode::OK | StatusCode::NOT_FOUND => Ok(()),
            StatusCode::FORBIDDEN => Err("not allowed to delete users"),
            _ => Err("refused"),
        }
    }
}

/// As one encoded segment nothing in it can lead elsewhere.
fn segment(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.".contains(&byte) {
            out.push(byte.into());
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}
