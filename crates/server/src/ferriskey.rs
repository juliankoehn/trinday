//! Adds and removes users at FerrisKey. The only part that knows more about it than OpenID Connect.

use std::fmt;
use std::time::Duration;

use app::Error;
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;

/// Needs a client whose service account may manage users and nothing else.
#[derive(Clone)]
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
        let token = self.token().await?;
        let url = Url::parse(&format!("{}/users/{}", self.realm, segment(subject))).map_err(|_| "address")?;
        let answer = self.client.delete(url).bearer_auth(token).send().await.map_err(|_| "not reachable")?;
        match answer.status() {
            StatusCode::NO_CONTENT | StatusCode::OK | StatusCode::NOT_FOUND => Ok(()),
            StatusCode::FORBIDDEN => Err("not allowed to delete users"),
            _ => Err("refused"),
        }
    }

    /// Makes an account unless there is one. The address counts as confirmed, because without a password only its mailbox leads in.
    pub(crate) async fn welcome(&self, email: &str) -> Result<(), &'static str> {
        let user = serde_json::json!({ "username": email, "email": email, "email_verified": true });
        let answer = self.client.post(format!("{}/users", self.realm)).bearer_auth(self.token().await?).json(&user).send().await.map_err(|_| "not reachable")?;
        match answer.status() {
            // It says the same when the address is taken.
            status if status.is_success() || status == StatusCode::BAD_REQUEST || status == StatusCode::CONFLICT => Ok(()),
            StatusCode::FORBIDDEN => Err("not allowed to add users"),
            _ => Err("refused"),
        }
    }

    /// Asks for a link that finishes the sign-in with this number. It does not say when nobody has the address.
    pub(crate) async fn send_link(&self, email: &str, attempt: uuid::Uuid) -> Result<(), &'static str> {
        let request = self.client.post(format!("{}/login-actions/send-magic-link", self.realm)).timeout(Duration::from_secs(45));
        let answer = request.header("cookie", format!("FERRISKEY_SESSION={attempt}")).json(&serde_json::json!({ "email": email })).send().await;
        if answer.map_err(|_| "not reachable")?.status().is_success() { Ok(()) } else { Err("refused") }
    }

    async fn token(&self) -> Result<String, &'static str> {
        let form = [("grant_type", "client_credentials"), ("client_id", &self.id), ("client_secret", &self.secret)];
        let answer = self.client.post(format!("{}/protocol/openid-connect/token", self.realm)).form(&form).send().await.map_err(|_| "not reachable")?;
        if !answer.status().is_success() {
            return Err("credentials refused");
        }
        let token: Token = answer.json().await.map_err(|_| "unexpected answer")?;
        Ok(token.access_token)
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
