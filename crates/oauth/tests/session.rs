use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Form, Json, Router, extract::State};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use oauth::{Pages, Provider, Secret, Session, SignInError, TokenError, Vault, VaultError, is_safe};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<Option<String>>>, Arc<Mutex<bool>>);
impl Vault for Memory {
    fn load(&self) -> Result<Option<Secret>, VaultError> {
        if *self.1.lock().unwrap() { return Err(VaultError) }
        Ok(self.0.lock().unwrap().clone().map(Secret::new))
    }
    fn save(&self, value: &Secret) -> Result<(), VaultError> {
        if *self.1.lock().unwrap() { return Err(VaultError) }
        *self.0.lock().unwrap() = Some(value.expose().into());
        Ok(())
    }
    fn clear(&self) -> Result<(), VaultError> {
        if *self.1.lock().unwrap() { return Err(VaultError) }
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<(String, HashMap<String, String>)>>>,
    /// Answers in order; without one every request gets fresh tokens that last an hour.
    answers: Arc<Mutex<VecDeque<(u16, Value)>>>,
}
impl Fake {
    fn refreshes(&self) -> Vec<String> {
        self.calls.lock().unwrap().iter().filter_map(|(_, form)| form.get("refresh_token").cloned()).collect()
    }
    fn answer(&self, status: u16, body: Value) {
        self.answers.lock().unwrap().push_back((status, body));
    }
}

async fn token(State(fake): State<Fake>, Form(form): Form<HashMap<String, String>>) -> (StatusCode, Json<Value>) {
    let n = {
        let mut calls = fake.calls.lock().unwrap();
        calls.push(("token".into(), form));
        calls.len()
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    let id = format!("x.{}.x", URL_SAFE_NO_PAD.encode(json!({ "sub": "auth0|1", "name": "Ada Lovelace", "email": "a@example.com" }).to_string()));
    let fresh = json!({ "access_token": format!("access-{n}"), "refresh_token": format!("refresh-{n}"), "id_token": id, "expires_in": 3600 });
    let (status, body) = fake.answers.lock().unwrap().pop_front().unwrap_or((200, fresh));
    (StatusCode::from_u16(status).unwrap(), Json(body))
}

async fn provider() -> (Provider, Fake) {
    let fake = Fake::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let found = json!({ "issuer": format!("{base}/"), "authorization_endpoint": format!("{base}/authorize"), "token_endpoint": format!("{base}/token"), "revocation_endpoint": format!("{base}/revoke") });
    let revoke = |State(fake): State<Fake>, Form(form): Form<HashMap<String, String>>| async move { fake.calls.lock().unwrap().push(("revoke".into(), form)) };
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(|| async move { Json(found) }))
        .route("/token", post(token))
        .route("/revoke", post(revoke))
        .with_state(fake.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Provider { issuer: format!("{base}/"), client_id: "client".into(), audience: "https://calendar".into(), ports: vec![], timeout: Duration::from_secs(5) }, fake)
}
fn pages() -> Pages {
    Pages { title: "Calendar".into(), done: "done".into(), cancelled: "cancelled".into() }
}
fn come_back(url: &str) {
    let query: HashMap<_, _> = Url::parse(url).unwrap().query_pairs().into_owned().collect();
    assert_eq!((query["audience"].as_str(), query["scope"].as_str()), ("https://calendar", "openid profile email offline_access"));
    let url = format!("{}?code=abc&state={}", query["redirect_uri"], query["state"]);
    tokio::spawn(async move { reqwest::get(url).await.unwrap() });
}
async fn signed_in() -> (Arc<Session<Memory>>, Memory, Fake) {
    let (provider, fake) = provider().await;
    let vault = Memory::default();
    let session = Arc::new(Session::new(provider, vault.clone()));
    session.sign_in(pages(), come_back).await.unwrap_or_else(|e| panic!("{e}"));
    (session, vault, fake)
}

#[tokio::test]
async fn a_sign_in_survives_a_restart() {
    let (provider, fake) = provider().await;
    let vault = Memory::default();
    let again = Provider { issuer: provider.issuer.clone(), client_id: "client".into(), audience: "https://calendar".into(), ports: vec![], timeout: provider.timeout };
    let session = Session::new(provider, vault.clone());
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut);
    assert!(session.account().await.is_none());
    let account = session.sign_in(pages(), come_back).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((account.id.as_deref(), account.email.as_deref(), account.kept), (Some("auth0|1"), Some("a@example.com"), true));
    assert_eq!(session.token().await.unwrap().expose(), "access-1");
    assert!(!vault.0.lock().unwrap().as_ref().unwrap().contains("access-1"), "the access token stays in memory");

    let session = Session::new(again, vault.clone());
    let account = session.account().await.unwrap();
    assert_eq!((account.name.as_deref(), account.email.as_deref()), (Some("Ada Lovelace"), Some("a@example.com")));
    assert_eq!(session.token().await.unwrap().expose(), "access-2");
    assert_eq!(fake.refreshes(), ["refresh-1"]);
    assert!(vault.0.lock().unwrap().as_ref().unwrap().contains("refresh-2"), "the new refresh token replaces the old one");
}

#[tokio::test]
async fn many_calls_at_once_renew_only_once() {
    let (session, _, fake) = signed_in().await;
    let old = session.token().await.unwrap();
    let (a, b, c) = tokio::join!(session.token_after(&old), session.token_after(&old), session.token_after(&old));
    assert!([a, b, c].iter().all(|token| token.as_ref().unwrap().expose() == "access-2"));
    assert_eq!(fake.refreshes(), ["refresh-1"]);
}

#[tokio::test]
async fn trouble_at_the_provider_does_not_sign_out() {
    let (session, _, fake) = signed_in().await;
    let old = session.token().await.unwrap();
    for (status, body) in [(500, json!({})), (429, json!({})), (401, json!({ "error": "invalid_client" })), (403, json!("blocked by a proxy"))] {
        fake.answer(status, body);
        assert_eq!(session.token_after(&old).await.unwrap_err(), TokenError::Unavailable);
    }
    assert_eq!(session.token_after(&old).await.unwrap().expose(), "access-6");
}

#[tokio::test]
async fn a_refused_refresh_token_ends_the_session_until_the_next_sign_in() {
    let (session, _, fake) = signed_in().await;
    let old = session.token().await.unwrap();
    fake.answer(403, json!({ "error": "invalid_grant" }));
    assert_eq!(session.token_after(&old).await.unwrap_err(), TokenError::SignedOut);
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut);
    assert!(session.account().await.is_none());
    assert_eq!(fake.refreshes().len(), 1, "a dead token is not tried again");
    session.sign_in(pages(), come_back).await.unwrap_or_else(|e| panic!("{e}"));
    assert!(session.token().await.is_ok());
}

#[tokio::test]
async fn signing_out_forgets_and_revokes() {
    let (session, vault, fake) = signed_in().await;
    session.sign_out().await.unwrap();
    assert!(vault.0.lock().unwrap().is_none());
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (kind, form) = fake.calls.lock().unwrap().last().unwrap().clone();
    assert_eq!((kind.as_str(), form["token"].as_str(), form["client_id"].as_str()), ("revoke", "refresh-1", "client"));
}

#[tokio::test]
async fn without_a_vault_the_sign_in_lasts_until_the_end() {
    let (provider, _) = provider().await;
    let vault = Memory::default();
    *vault.1.lock().unwrap() = true;
    let session = Arc::new(Session::new(provider, vault.clone()));
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut, "which offers to sign in");
    assert!(!session.sign_in(pages(), come_back).await.unwrap_or_else(|e| panic!("{e}")).kept);
    assert!(session.token().await.is_ok());
    session.sign_out().await.unwrap();
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut);
}

#[tokio::test]
async fn a_kept_sign_in_that_cannot_be_removed_stays() {
    let (session, vault, _) = signed_in().await;
    *vault.1.lock().unwrap() = true;
    assert!(session.sign_out().await.is_err());
    assert!(session.token().await.is_ok());
    session.drop_account().await;
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut, "a deleted account is left in any case");
}

#[tokio::test]
async fn signing_in_first_tries_the_vault_again() {
    let (_, vault, _) = signed_in().await;
    let (provider, _) = provider().await;
    *vault.1.lock().unwrap() = true;
    let session = Session::new(provider, vault.clone());
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut);
    *vault.1.lock().unwrap() = false;
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut, "asking may open a window each time");
    let account = session.sign_in(pages(), |_| panic!("no browser needed")).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(account.id.as_deref(), Some("auth0|1"));
    assert!(session.token().await.is_ok());
}

#[tokio::test]
async fn a_sign_in_that_ends_after_signing_out_does_not_count() {
    let (session, vault, fake) = signed_in().await;
    let old = session.token().await.unwrap();
    // A slow renewal keeps the state busy while both others wait for it.
    let (_, late, out) = tokio::join!(session.token_after(&old), session.sign_in(pages(), come_back), async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        session.sign_out().await
    });
    assert!(out.is_ok() && matches!(late, Err(SignInError::Cancelled)));
    assert!(vault.0.lock().unwrap().is_none());
    assert_eq!(session.token().await.unwrap_err(), TokenError::SignedOut);
    drop(fake);
}

#[tokio::test]
async fn a_waiting_sign_in_can_be_cancelled_and_is_replaced_by_the_next() {
    let (provider, _) = provider().await;
    let session = Session::new(provider, Memory::default());
    let cancelled = session.sign_in(pages(), |_| session.cancel()).await;
    assert!(matches!(cancelled, Err(SignInError::Cancelled)));
    let first = session.sign_in(pages(), |_| {});
    let second = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        session.sign_in(pages(), come_back).await
    };
    let (first, second) = tokio::join!(first, second);
    assert!(matches!(first, Err(SignInError::Cancelled)) && second.is_ok());
}

#[tokio::test]
async fn another_issuer_than_asked_for_is_refused() {
    let (mut provider, _) = provider().await;
    provider.issuer = provider.issuer.trim_end_matches('/').into();
    let session = Session::new(provider, Memory::default());
    assert!(matches!(session.sign_in(pages(), |_| panic!("opened")).await, Err(SignInError::Network)));
}

#[test]
fn only_encrypted_or_local_addresses_are_safe() {
    assert!(["https://a.eu", "http://127.0.0.1:1", "http://localhost", "http://[::1]/x"].iter().all(|url| is_safe(url)));
    assert!(["http://a.eu", "http://127.0.0.1.a.eu", "http://localhost.a.eu", "ftp://localhost", "x"].iter().all(|url| !is_safe(url)));
}
