//! Lets programs with an AI into Trinday, by OAuth 2.1. The page that asks the user is part of the app, at `/connect`.
//!
//! Programs introduce themselves (RFC 7591), and nothing is stored about that: who they say they are is their id. Anyone can
//! claim any name, so what counts is the address the answer goes to, and that is what the user gets to see.

use std::sync::Arc;

use app::assistant::{Assistant, Claim, Entry, Keys, Right};
use app::sync::Provider;
use app::{Error, Identity, Service, Store};
use axum::extract::rejection::{FormRejection, JsonRejection};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Form, Json, Router};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use oauth::random;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::booking::Site;
use crate::{Failure, Reply, complete, token};

const REGISTER: &str = "/auth/assistants/register";
const TOKEN: &str = "/auth/assistants/token";
const METADATA: &str = "/.well-known/oauth-protected-resource/mcp";
const LONGEST_NAME: usize = 100;
const LONGEST_ADDRESS: usize = 500;
const MOST_ADDRESSES: usize = 10;

pub(crate) fn router<I: Identity, S: Store, P: Provider>() -> Router<Arc<Service<I, S, P>>> {
    Router::new()
        .route("/.well-known/oauth-protected-resource", get(resource))
        .route(METADATA, get(resource))
        .route("/.well-known/oauth-authorization-server", get(issuer))
        .route(REGISTER, post(register))
        .route(TOKEN, post(keys::<I, S, P>))
        .layer(DefaultBodyLimit::max(32 * 1024))
}

/// Where programs find out how to get in.
pub(crate) fn metadata(site: &str) -> String {
    format!("{site}{METADATA}")
}
pub(crate) fn address(site: &str) -> String {
    format!("{site}/mcp")
}

/// Whoever runs the server without the app in a browser has no page to ask the user on.
fn open(site: &str) -> Result<(), Failure> {
    if site.is_empty() { Err(Error::NotFound.into()) } else { Ok(()) }
}

fn scopes() -> Vec<&'static str> {
    Right::ALL.iter().map(|right| right.name()).collect()
}

async fn resource(Extension(Site(site)): Extension<Site>) -> Reply<Value> {
    open(&site)?;
    Ok(Json(json!({ "resource": address(&site), "resource_name": "Trinday", "authorization_servers": [site], "scopes_supported": scopes(), "bearer_methods_supported": ["header"] })))
}

async fn issuer(Extension(Site(site)): Extension<Site>) -> Reply<Value> {
    open(&site)?;
    Ok(Json(json!({
        "issuer": site, "authorization_endpoint": format!("{site}/connect"), "token_endpoint": format!("{site}{TOKEN}"), "registration_endpoint": format!("{site}{REGISTER}"),
        "scopes_supported": scopes(), "response_types_supported": ["code"], "response_modes_supported": ["query"], "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"], "token_endpoint_auth_methods_supported": ["none"], "authorization_response_iss_parameter_supported": true,
    })))
}

/// Who a program says it is. In base64 this is its id.
#[derive(Serialize, Deserialize)]
struct Client {
    #[serde(rename = "n")]
    name: String,
    #[serde(rename = "r")]
    redirects: Vec<String>,
}

impl Client {
    fn id(&self) -> String {
        BASE64_URL_SAFE_NO_PAD.encode(json!(self).to_string())
    }
    /// The id may be made up, so everything about it is checked again.
    fn read(id: &str) -> Option<Self> {
        let client: Self = serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(id).ok()?).ok()?;
        client.is_fine().then_some(client)
    }
    fn is_fine(&self) -> bool {
        (1..=LONGEST_NAME).contains(&self.name.chars().count())
            && !self.name.contains(char::is_control)
            && (1..=MOST_ADDRESSES).contains(&self.redirects.len())
            && self.redirects.iter().all(|address| landing(address).is_some())
    }
    fn allows(&self, address: &str) -> bool {
        self.redirects.iter().any(|known| known == address || is_same_program(known, address))
    }
}

/// Where the browser may go with the answer: an encrypted page, or a program on the computer of the user.
fn landing(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok().filter(|_| address.len() <= LONGEST_ADDRESS && oauth::is_safe(address))?;
    (url.fragment().is_none() && url.username().is_empty() && url.password().is_none()).then_some(url)
}

/// Programs on the computer of the user take whatever port is free (RFC 8252).
fn is_same_program(known: &str, address: &str) -> bool {
    let without_port = |address: &str| landing(address).filter(|url| url.scheme() == "http").and_then(|mut url| url.set_port(None).ok().map(|()| url));
    without_port(known).is_some_and(|known| Some(known) == without_port(address))
}

#[derive(Deserialize)]
struct Introduction {
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

/// An error as OAuth wants it.
fn refuse(error: &str) -> Response {
    (StatusCode::BAD_REQUEST, [(header::CACHE_CONTROL, "no-store")], Json(json!({ "error": error }))).into_response()
}

async fn register(Extension(Site(site)): Extension<Site>, body: Result<Json<Introduction>, JsonRejection>) -> Result<Response, Failure> {
    open(&site)?;
    let Ok(Json(asked)) = body else { return Ok(refuse("invalid_client_metadata")) };
    // Some also bring addresses of apps that we do not support.
    let redirects: Vec<_> = asked.redirect_uris.into_iter().filter(|address| landing(address).is_some()).take(MOST_ADDRESSES).collect();
    let Some(first) = redirects.first().and_then(|address| landing(address)) else { return Ok(refuse("invalid_redirect_uri")) };
    let name: String = asked.client_name.unwrap_or_default().chars().filter(|c| !c.is_control()).take(LONGEST_NAME).collect();
    let name = if name.trim().is_empty() { host_of(&first) } else { name.trim().to_owned() };
    let client = Client { name, redirects };
    let answer = json!({
        "client_id": client.id(), "client_name": client.name, "redirect_uris": client.redirects, "token_endpoint_auth_method": "none",
        "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"],
    });
    Ok((StatusCode::CREATED, [(header::CACHE_CONTROL, "no-store")], Json(answer)).into_response())
}

fn host_of(url: &Url) -> String {
    url.host_str().unwrap_or_default().to_owned()
}

/// The query the program sent the user to `/connect` with.
#[derive(Deserialize)]
pub(crate) struct Asked {
    response_type: String,
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    code_challenge_method: String,
    scope: Option<String>,
    state: Option<String>,
    resource: Option<String>,
}

impl Asked {
    /// Nothing is sent back to a program that asks in a wrong way, because its address may be the wrong part.
    fn check(&self, site: &str) -> Result<(Client, Url), Error> {
        let client = Client::read(&self.client_id).filter(|client| client.allows(&self.redirect_uri)).ok_or(Error::Invalid)?;
        let url = landing(&self.redirect_uri).ok_or(Error::Invalid)?;
        let ours = self.resource.as_ref().is_none_or(|resource| is_ours(resource, site));
        let proof = self.code_challenge_method == "S256" && self.code_challenge.len() == 43 && BASE64_URL_SAFE_NO_PAD.decode(&self.code_challenge).is_ok();
        let short = self.state.as_ref().is_none_or(|state| state.len() <= 4096);
        if ours && proof && short && self.response_type == "code" { Ok((client, url)) } else { Err(Error::Invalid) }
    }
    fn rights(&self) -> Vec<Right> {
        let named = |right: &Right| self.scope.as_ref().is_some_and(|scope| scope.split_whitespace().any(|name| name == right.name()));
        let any = Right::ALL.iter().any(named);
        Right::ALL.into_iter().filter(|right| !any || *right == Right::Read || named(right)).collect()
    }
    fn answer(&self, mut url: Url, site: &str, name: &str, value: &str) -> String {
        url.query_pairs_mut().append_pair(name, value);
        if let Some(state) = &self.state {
            url.query_pairs_mut().append_pair("state", state);
        }
        url.query_pairs_mut().append_pair("iss", site);
        url.into()
    }
}

fn is_ours(resource: &str, site: &str) -> bool {
    resource.trim_end_matches('/') == address(site)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub(crate) enum Command {
    /// Who asks, and for what.
    Describe { request: Asked },
    Admit { request: Asked, rights: Vec<Right> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Shown {
    #[serde(flatten)]
    assistant: Assistant,
    host: String,
}

pub(crate) async fn list<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Extension(Site(site)): Extension<Site>, Path(workspace): Path<Uuid>, headers: HeaderMap) -> Reply<Value> {
    let known = service.assistants(&token(&headers)?, workspace).await?;
    let shown: Vec<_> = known.into_iter().map(|assistant| Shown { host: landing(&assistant.redirect).as_ref().map(host_of).unwrap_or_default(), assistant }).collect();
    Ok(Json(json!({ "url": (!site.is_empty()).then(|| address(&site)), "assistants": shown })))
}

pub(crate) async fn manage<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Extension(Site(site)): Extension<Site>,
    Path(workspace): Path<Uuid>,
    headers: HeaderMap,
    body: Result<Json<Command>, JsonRejection>,
) -> Reply<Value> {
    let token = token(&headers)?;
    let Json(command) = body.map_err(|_| Error::Invalid)?;
    // Before anything else, so that nobody learns from the answer whether a workspace exists.
    service.assistants(&token, workspace).await?;
    open(&site)?;
    match command {
        Command::Describe { request } => {
            let (client, url) = request.check(&site)?;
            let host = host_of(&url);
            let deny = request.answer(url, &site, "error", "access_denied");
            Ok(Json(json!({ "name": client.name, "host": host, "rights": request.rights(), "deny": deny })))
        }
        Command::Admit { request, rights } => {
            let (client, url) = request.check(&site)?;
            let code = random();
            let entry = Entry { name: client.name.as_str().into(), client: request.client_id.clone(), redirect: request.redirect_uri.clone(), proof: request.code_challenge.clone(), rights };
            service.admit(&token, workspace, &entry, &code).await?;
            Ok(Json(json!({ "url": request.answer(url, &site, "code", &code) })))
        }
    }
}

pub(crate) async fn dismiss<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, assistant)): Path<(Uuid, Uuid)>, headers: HeaderMap) -> Reply<Value> {
    service.dismiss(&token(&headers)?, workspace, assistant).await?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct Wanted {
    grant_type: String,
    client_id: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    resource: Option<String>,
}

async fn keys<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Extension(Site(site)): Extension<Site>, body: Result<Form<Wanted>, FormRejection>) -> Result<Response, Failure> {
    open(&site)?;
    let Ok(Form(wanted)) = body else { return Ok(refuse("invalid_request")) };
    if wanted.resource.as_ref().is_some_and(|resource| !is_ours(resource, &site)) {
        return Ok(refuse("invalid_target"));
    }
    let Some(client) = wanted.client_id else { return Ok(refuse("invalid_request")) };
    // Goes on when the program hangs up, or a used key would be lost without a new one.
    let given = match wanted.grant_type.as_str() {
        "authorization_code" => {
            let (Some(code), Some(redirect), Some(verifier)) = (wanted.code, wanted.redirect_uri, wanted.code_verifier) else { return Ok(refuse("invalid_request")) };
            complete(async move {
                let keys = Keys { token: random(), refresh: format!("{}.{}", random(), random()) };
                let rights = service.redeem(&Claim { code: &code, client: &client, redirect: &redirect, proof: &oauth::challenge(&verifier) }, &keys).await?;
                Ok((keys, rights))
            })
            .await
        }
        "refresh_token" => {
            let Some(spent) = wanted.refresh_token else { return Ok(refuse("invalid_request")) };
            complete(async move { service.turn_keys(&spent, &client).await }).await
        }
        _ => return Ok(refuse("unsupported_grant_type")),
    };
    let (keys, rights) = match given {
        Err(Error::Unauthenticated) => return Ok(refuse("invalid_grant")),
        given => given?,
    };
    let scope = rights.iter().map(|right| right.name()).collect::<Vec<_>>().join(" ");
    let answer = json!({ "access_token": keys.token, "token_type": "Bearer", "expires_in": 3600, "refresh_token": keys.refresh, "scope": scope });
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(answer)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_only_go_to_encrypted_pages_and_to_this_computer() {
        for fine in ["https://claude.ai/api/mcp/auth_callback", "http://localhost:3118/callback", "http://127.0.0.1/", "http://[::1]:9/x"] {
            assert!(landing(fine).is_some(), "{fine}");
        }
        for bad in ["http://claude.ai/x", "cursor://x/y", "javascript:alert(1)", "https://claude.ai@evil.example/x", "https://a.example/#x", "data:text/html,x", "", "/x", "http://localhost.evil.example/"] {
            assert!(landing(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_the_port_of_a_program_on_this_computer_may_differ() {
        let client = Client { name: "x".into(), redirects: vec!["http://localhost:1/callback".into(), "https://a.example/back".into()] };
        assert!(client.allows("http://localhost:54321/callback") && client.allows("https://a.example/back"));
        for other in ["http://localhost:1/other", "http://127.0.0.1:1/callback", "https://a.example:444/back", "https://a.example/back?x", "https://localhost/callback"] {
            assert!(!client.allows(other), "{other}");
        }
    }

    #[test]
    fn an_id_that_was_made_up_is_checked_too() {
        let id = |client: Value| BASE64_URL_SAFE_NO_PAD.encode(client.to_string());
        assert!(Client::read(&id(json!({ "n": "x", "r": ["https://a.example/"] }))).is_some());
        for bad in [json!({ "n": "", "r": ["https://a.example/"] }), json!({ "n": "x", "r": [] }), json!({ "n": "x", "r": ["http://a.example/"] }), json!({ "n": "a\nb", "r": ["https://a.example/"] }), json!(1)] {
            assert!(Client::read(&id(bad)).is_none());
        }
        assert!(Client::read("%%").is_none());
    }
}
