//! Sign-in with a browser. It gets a cookie that no script can read, and never a token.

use std::collections::BTreeMap;
use std::sync::Arc;

use app::sync::Provider;
use app::{Error, Identity, Profile, Service, Store};
use axum::extract::{Query, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{AppendHeaders, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use oauth::{SignInError, Start, Website, random};
use serde::Deserialize;
use serde_json::json;

use crate::grant::Grantor;
use crate::{Failure, Reply};

/// Browsers accept these names only from the site itself, encrypted and for the whole site.
const SESSION: &str = "__Host-session";
const ATTEMPT: &str = "__Host-sign-in";
const KEPT: u32 = 30 * 24 * 3600;

pub struct Web {
    website: Website,
    grantors: Vec<Grantor>,
    pub(crate) site: String,
}

impl Web {
    /// `site` is the address of the interface, without a slash at the end.
    pub fn new(site: &str, issuer: String, client_id: String, audience: String) -> Result<Self, &'static str> {
        if !oauth::is_safe(site) || site.ends_with('/') {
            return Err("CALENDAR_WEB_URL needs https and no slash at the end");
        }
        Ok(Self { website: Website::new(issuer, client_id, audience, format!("{site}/auth/callback")), grantors: vec![], site: site.to_owned() })
    }

    /// People can connect their Google calendars.
    pub fn with_google(mut self, keys: &google::Keys) -> Self {
        self.grantors.push(Grantor { path: "google", provider: google::GOOGLE, config: keys.config(), needed: google::SCOPES.into(), approval: None });
        self
    }
    /// People can connect their calendars at Microsoft 365.
    pub fn with_microsoft(mut self, keys: &microsoft::Keys) -> Self {
        // Microsoft does not list the one for staying signed in.
        self.grantors.push(Grantor { path: "microsoft", provider: microsoft::MICROSOFT, config: keys.config(), needed: vec![microsoft::SCOPES[0]], approval: keys.approval(&format!("{}/auth/calendar/microsoft/approved", self.site)) });
        self
    }
    /// What people pass on to their administrator, by provider.
    pub(crate) fn approvals(&self) -> BTreeMap<&'static str, String> {
        let asked = self.grantors.iter().filter(|grantor| grantor.approval.is_some());
        asked.map(|grantor| (grantor.provider, format!("{}/auth/calendar/{}/approve", self.site, grantor.path))).collect()
    }
    pub(crate) fn grantor(&self, path: &str) -> Option<&Grantor> {
        self.grantors.iter().find(|grantor| grantor.path == path)
    }
}

pub(crate) fn router<I: Identity, S: Store, P: Provider>(web: Web) -> Router<Arc<Service<I, S, P>>> {
    Router::new()
        .route("/auth/sign-in", get(sign_in))
        .route("/auth/callback", get(callback::<I, S, P>))
        .route("/auth/account", get(account::<I, S, P>))
        .route("/auth/sign-out", post(sign_out::<I, S, P>))
        .merge(crate::grant::router())
        .layer(Extension(Arc::new(web)))
}

pub(crate) fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let pairs = headers.get_all(header::COOKIE).iter().filter_map(|value| value.to_str().ok()).flat_map(|value| value.split(';'));
    pairs.filter_map(|pair| pair.trim().split_once('=')).find(|(found, _)| *found == name).map(|(_, value)| value)
}

/// What opens the sign-in of this browser. Counts only for requests of our own pages, so no other site can act for the user.
pub(crate) fn key(headers: &HeaderMap) -> Option<&str> {
    let own = headers.get("sec-fetch-site").is_some_and(|site| site == "same-origin");
    cookie(headers, SESSION).filter(|_| own)
}

/// Lax, because the browser comes back from the sign-in service, which is another site.
fn attempt(value: &str, seconds: u32) -> String {
    format!("{ATTEMPT}={value}; Path=/; Max-Age={seconds}; Secure; HttpOnly; SameSite=Lax")
}
fn session(value: &str, seconds: u32) -> String {
    format!("{SESSION}={value}; Path=/; Max-Age={seconds}; Secure; HttpOnly; SameSite=Strict")
}

pub(crate) fn go(to: &str, cookies: Vec<String>) -> Response {
    let Ok(to) = HeaderValue::from_str(to) else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    let headers = [(header::LOCATION, to), (header::CACHE_CONTROL, HeaderValue::from_static("no-store")), (header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"))];
    (StatusCode::SEE_OTHER, headers, AppendHeaders(cookies.into_iter().map(|cookie| (header::SET_COOKIE, cookie)))).into_response()
}

/// With `?new` the page for signing in opens on signing up. Of all we send along, the service hands it only the state.
async fn sign_in(Extension(web): Extension<Arc<Web>>, RawQuery(query): RawQuery) -> Response {
    let mut start = Start::new();
    if query.as_deref() == Some("new") {
        start.state += "-new";
    }
    match web.website.address(&start).await {
        Ok(url) => go(&url, vec![attempt(&format!("{}.{}", start.state, start.verifier), 900)]),
        Err(_) => go("/?signIn=unavailable", vec![]),
    }
}

#[derive(Deserialize)]
struct Answer {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn callback<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Extension(web): Extension<Arc<Web>>,
    Query(answer): Query<Answer>,
    headers: HeaderMap,
) -> Response {
    let work = async {
        // Only the browser that started may finish, or someone could sign others in to their own account.
        let (state, verifier) = cookie(&headers, ATTEMPT).and_then(|value| value.split_once('.')).ok_or("failed")?;
        if state.is_empty() || answer.state.as_deref() != Some(state) {
            return Err("failed");
        }
        if let Some(error) = &answer.error {
            if error == "access_denied" {
                return Err("denied");
            }
            // Anything else is a mistake in the setup. Anyone can write into this address, so only plain codes reach the log.
            let code = if error.len() <= 40 && error.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') { error } else { "unknown" };
            tracing::warn!(code, "the sign-in service refused");
        }
        let code = answer.code.as_deref().ok_or("failed")?;
        let found = web.website.finish(code, verifier).await.map_err(|error| if matches!(error, SignInError::Network) { "unavailable" } else { "failed" })?;
        let key = random();
        let profile = Profile { name: found.name, email: found.email };
        service.sign_in(found.access.expose(), &key, &profile).await.map_err(|error| if error == Error::Unauthenticated { "failed" } else { "unavailable" })?;
        Ok(key)
    };
    match work.await {
        Ok(key) => go("/", vec![attempt("", 0), session(&key, KEPT)]),
        Err(why) => go(&format!("/?signIn={why}"), vec![attempt("", 0)]),
    }
}

async fn account<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, headers: HeaderMap) -> Reply<serde_json::Value> {
    let (subject, profile) = service.signed_in(key(&headers).ok_or(Error::Unauthenticated)?).await?;
    Ok(Json(json!({ "id": subject.subject, "name": profile.name, "email": profile.email })))
}

async fn sign_out<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, headers: HeaderMap) -> Result<Response, Failure> {
    service.sign_out(key(&headers).ok_or(Error::Unauthenticated)?).await?;
    Ok(([(header::SET_COOKIE, session("", 0))], Json(json!({}))).into_response())
}
