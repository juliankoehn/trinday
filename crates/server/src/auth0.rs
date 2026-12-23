//! Removes users at Auth0. The only part that knows more about it than OpenID Connect.

use std::fmt;
use std::time::Duration;

use app::Error;
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use serde_json::json;

/// Needs an application that may use the management API with `delete:users` and nothing else.
pub struct Auth0 {
    base: Url,
    client: Client,
    id: String,
    secret: String,
}

impl fmt::Debug for Auth0 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Auth0")
    }
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

impl Auth0 {
    /// `tenant` is the address Auth0 gave the tenant. The management API does not answer to an own domain.
    pub fn new(tenant: &str, id: String, secret: String) -> Result<Self, &'static str> {
        if !oauth::is_safe(tenant) {
            return Err("the tenant needs https");
        }
        let base = Url::parse(tenant).map_err(|_| "the tenant is no address")?;
        // Both requests have to fit into the time the app waits for an answer.
        let client = Client::builder().timeout(Duration::from_secs(5)).redirect(reqwest::redirect::Policy::none()).build();
        Ok(Self { base, client: client.map_err(|_| "no connection possible")?, id, secret })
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
        let audience = self.base.join("api/v2/").map_err(|_| "address")?;
        let body = json!({ "grant_type": "client_credentials", "client_id": self.id, "client_secret": self.secret, "audience": audience.as_str() });
        let url = self.base.join("oauth/token").map_err(|_| "address")?;
        let answer = self.client.post(url).json(&body).send().await.map_err(|_| "not reachable")?;
        if !answer.status().is_success() {
            return Err("credentials refused");
        }
        let token: Token = answer.json().await.map_err(|_| "unexpected answer")?;
        let url = Url::parse(&format!("{audience}users/{}", segment(subject))).map_err(|_| "address")?;
        let answer = self.client.delete(url).bearer_auth(token.access_token).send().await.map_err(|_| "not reachable")?;
        match answer.status() {
            StatusCode::NO_CONTENT | StatusCode::OK | StatusCode::NOT_FOUND => Ok(()),
            StatusCode::FORBIDDEN => Err("not allowed to delete users"),
            _ => Err("refused"),
        }
    }
}

/// Subjects look like `auth0|1`. As one encoded segment nothing in them can lead elsewhere.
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
