//! Sign-in for a website, whose server receives the answer.

use std::time::Duration;

use tokio::sync::OnceCell;

use crate::session::{Endpoints, claims_of, discover};
use crate::sign_in::{Pages, ProviderConfig, Secret, SignInError, Start, address, redeem};

/// A public client: the code is bound to the browser with PKCE, so there is no secret to keep.
pub struct Website {
    pub issuer: String,
    pub client_id: String,
    /// The server the access token is for.
    pub audience: String,
    /// Registered with the provider.
    pub redirect: String,
    endpoints: OnceCell<Endpoints>,
}

pub struct SignedIn {
    pub access: Secret,
    pub name: Option<String>,
    pub email: Option<String>,
}

impl Website {
    pub fn new(issuer: String, client_id: String, audience: String, redirect: String) -> Self {
        Self { issuer, client_id, audience, redirect, endpoints: OnceCell::new() }
    }

    /// Where the browser has to go.
    pub async fn address(&self, start: &Start) -> Result<String, SignInError> {
        address(&self.config().await?, &self.redirect, start)
    }

    pub async fn finish(&self, code: &str, verifier: &str) -> Result<SignedIn, SignInError> {
        let tokens = redeem(&self.config().await?, &self.redirect, code, verifier).await?;
        let claims = tokens.id.as_ref().and_then(claims_of).unwrap_or_default();
        Ok(SignedIn { access: tokens.access, name: claims.name, email: claims.email })
    }

    async fn config(&self) -> Result<ProviderConfig, SignInError> {
        let endpoints = self.endpoints.get_or_try_init(|| discover(&self.issuer)).await.map_err(|_| SignInError::Network)?.clone();
        Ok(ProviderConfig {
            auth_url: endpoints.authorization_endpoint,
            token_url: endpoints.token_endpoint,
            client_id: self.client_id.clone(),
            client_secret: None,
            scopes: ["openid", "profile", "email"].map(Into::into).into(),
            // The browser may still know someone from before. The user decides who signs in.
            extra: vec![("audience".into(), self.audience.clone()), ("prompt".into(), "login".into())],
            ports: vec![],
            timeout: Duration::ZERO,
            pages: Pages { title: String::new(), done: String::new(), cancelled: String::new() },
        })
    }
}
