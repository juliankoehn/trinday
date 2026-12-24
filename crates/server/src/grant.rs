//! Access to calendars that people give by signing in at the provider, which is not a sign-in to this app.
//!
//! The browser comes back from another site, so it does not send who is signed in here. The answer waits in a cookie
//! that no script can read, until our own page asks to finish.

use std::sync::Arc;

use app::sync::Provider;
use app::{Error, Identity, Service, Store};
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use oauth::{ProviderConfig, SignInError, Start, address, redeem};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::web::{Web, cookie, go, key};
use crate::{Failure, token};

const GRANT: &str = "__Host-grant";

/// A provider where people can give access.
pub(crate) struct Grantor {
    /// Its name in our addresses, which the provider knows as well.
    pub path: &'static str,
    pub provider: &'static str,
    pub config: ProviderConfig,
    /// Without these an account is of no use.
    pub needed: Vec<&'static str>,
}

impl Grantor {
    fn redirect(&self, web: &Web) -> String {
        format!("{}/auth/calendar/{}/callback", web.site, self.path)
    }
    fn page(&self, end: &str) -> String {
        format!("/settings/integrations/{}?connect={end}", self.provider)
    }
    /// Some providers leave out where a scope belongs.
    fn has_all(&self, given: &str) -> bool {
        let short = |scope: &str| scope.rsplit('/').next().unwrap_or_default().to_lowercase();
        self.needed.iter().all(|scope| given.split(' ').any(|one| short(one) == short(scope)))
    }
}

pub(crate) fn router<I: Identity, S: Store, P: Provider>() -> Router<Arc<Service<I, S, P>>> {
    Router::new()
        .route("/auth/calendar/{to}", post(start::<I, S, P>))
        .route("/auth/calendar/{to}/callback", get(callback))
        .route("/auth/calendar/{to}/finish", post(finish::<I, S, P>))
}

/// Lax, because the browser comes back from another site.
fn kept(value: &str, seconds: u32) -> String {
    format!("{GRANT}={value}; Path=/; Max-Age={seconds}; Secure; HttpOnly; SameSite=Lax")
}

#[derive(Deserialize)]
struct Begin {
    workspace: Uuid,
}

async fn start<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path(to): Path<String>,
    Extension(web): Extension<Arc<Web>>,
    headers: HeaderMap,
    body: Result<Json<Begin>, JsonRejection>,
) -> Result<Response, Failure> {
    service.signed_in(key(&headers).ok_or(Error::Unauthenticated)?).await?;
    let Json(Begin { workspace }) = body.map_err(|_| Error::Invalid)?;
    let grantor = web.grantor(&to).ok_or(Error::NotFound)?;
    let start = Start::new();
    let url = address(&grantor.config, &grantor.redirect(&web), &start).map_err(|_| Error::Provider)?;
    let cookie = kept(&format!("{to}.{}.{}.{workspace}", start.state, start.verifier), 900);
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "url": url }))).into_response())
}

#[derive(Deserialize)]
struct Answer {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn callback(Path(to): Path<String>, Extension(web): Extension<Arc<Web>>, Query(answer): Query<Answer>, headers: HeaderMap) -> Response {
    let Some(grantor) = web.grantor(&to) else { return Failure(Error::NotFound).into_response() };
    // Only the browser that started may go on, or someone could slip their own calendars to others.
    let begun = cookie(&headers, GRANT).filter(|value| value.split('.').count() == 4 && value.split('.').next() == Some(to.as_str()));
    let same = begun.and_then(|value| value.split('.').nth(1)).is_some_and(|state| !state.is_empty() && answer.state.as_deref() == Some(state));
    // The code goes into a cookie, so it must not be able to end one.
    let code = answer.code.filter(|code| code.len() <= 3000 && code.bytes().all(|b| b.is_ascii_graphic() && !b"\",;\\".contains(&b)));
    match (begun, code) {
        (Some(begun), Some(code)) if same => go(&grantor.page("finish"), vec![kept(&format!("{begun}.{code}"), 300)]),
        _ if same && answer.error.as_deref() == Some("access_denied") => go(&grantor.page("denied"), vec![kept("", 0)]),
        _ => go(&grantor.page("failed"), vec![kept("", 0)]),
    }
}

#[derive(Deserialize)]
struct Finish {
    workspace: Uuid,
    /// The zone for events that name none.
    tz: String,
}

async fn finish<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path(to): Path<String>,
    Extension(web): Extension<Arc<Web>>,
    headers: HeaderMap,
    body: Result<Json<Finish>, JsonRejection>,
) -> Response {
    let work = async {
        key(&headers).ok_or(Error::Unauthenticated)?;
        let Json(Finish { workspace, tz }) = body.map_err(|_| Error::Invalid)?;
        let grantor = web.grantor(&to).ok_or(Error::NotFound)?;
        let mut parts = cookie(&headers, GRANT).ok_or(Error::Refused)?.splitn(5, '.');
        // Each provider gets only its own.
        if parts.next() != Some(to.as_str()) {
            return Err(Error::Refused);
        }
        parts.next();
        let (Some(verifier), Some(started), Some(code)) = (parts.next(), parts.next(), parts.next()) else { return Err(Error::Refused) };
        // Someone else may have signed in here meanwhile.
        if started != workspace.to_string() {
            return Err(Error::Refused);
        }
        let tokens = redeem(&grantor.config, &grantor.redirect(&web), code, verifier).await.map_err(|error| match error {
            SignInError::InvalidGrant => Error::Refused,
            SignInError::Token(status) => {
                tracing::warn!(status, provider = grantor.provider, "the provider refused the code");
                Error::Provider
            }
            _ => Error::Provider,
        })?;
        // People can leave out parts of what they are asked for.
        if tokens.scope.is_some_and(|given| !grantor.has_all(&given)) {
            return Err(Error::Refused);
        }
        let grant = tokens.refresh.ok_or(Error::Refused)?;
        service.connect_granted(&token(&headers)?, workspace, grantor.provider, grant.expose(), &tz).await
    };
    // The code works only once.
    let done = [(header::SET_COOKIE, kept("", 0))];
    match work.await {
        Ok(id) => (done, Json(json!({ "id": id }))).into_response(),
        Err(error) => (done, Failure(error)).into_response(),
    }
}
