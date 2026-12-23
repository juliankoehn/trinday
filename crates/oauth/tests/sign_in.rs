use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{Form, Json, Router, extract::State, http::StatusCode, routing::post};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use oauth::{Pages, ProviderConfig, SignInError, sign_in};
use tokio::net::TcpListener;
use url::Url;

type Calls = Arc<Mutex<Vec<HashMap<String, String>>>>;

async fn token(State(calls): State<Calls>, Form(form): Form<HashMap<String, String>>) -> (StatusCode, Json<serde_json::Value>) {
    calls.lock().unwrap().push(form);
    let body = serde_json::json!({ "access_token": "access-123", "refresh_token": "refresh-456", "expires_in": 3600 });
    (StatusCode::OK, Json(body))
}

async fn provider(ports: Vec<u16>) -> (ProviderConfig, Calls) {
    let calls = Calls::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().route("/token", post(token)).with_state(calls.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let cfg = ProviderConfig {
        auth_url: format!("{base}/authorize"),
        token_url: format!("{base}/token"),
        client_id: "client".into(),
        client_secret: None,
        scopes: vec!["openid".into(), "offline_access".into()],
        extra: vec![],
        ports,
        timeout: Duration::from_secs(5),
        pages: Pages { title: "Calendar".into(), done: "done".into(), cancelled: "cancelled".into() },
    };
    (cfg, calls)
}

fn query(url: &str) -> HashMap<String, String> {
    Url::parse(url).unwrap().query_pairs().into_owned().collect()
}

/// Plays the browser: goes back to the app with `params`, where `{state}` stands for the real state.
fn come_back(auth_url: &str, params: &str) {
    let q = query(auth_url);
    let url = format!("{}?{}", q["redirect_uri"], params.replace("{state}", &q["state"]));
    tokio::spawn(async move { reqwest::get(url).await.unwrap().text().await.unwrap() });
}

#[tokio::test]
async fn returns_tokens_with_pkce() {
    let (cfg, calls) = provider(vec![]).await;
    let mut seen = HashMap::new();
    let tokens = sign_in(&cfg, |url| {
        seen = query(url);
        come_back(url, "code=abc&state={state}");
    })
    .await
    .unwrap();
    assert_eq!(tokens.access.expose(), "access-123");
    assert_eq!(tokens.refresh.unwrap().expose(), "refresh-456");
    assert_eq!(seen["code_challenge_method"], "S256");
    assert_eq!(seen["scope"], "openid offline_access");
    let form = calls.lock().unwrap()[0].clone();
    assert_eq!(form["code"], "abc");
    assert_eq!(form["redirect_uri"], seen["redirect_uri"]);
    assert_eq!(URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"])), seen["code_challenge"]);
}

#[tokio::test]
async fn denied_consent_is_reported() {
    let (cfg, _) = provider(vec![]).await;
    let result = sign_in(&cfg, |url| come_back(url, "error=access_denied&state={state}")).await;
    assert!(matches!(result, Err(SignInError::Denied(reason)) if reason == "access_denied"));
}

#[tokio::test]
async fn a_foreign_answer_is_turned_away_and_the_wait_goes_on() {
    let (cfg, calls) = provider(vec![]).await;
    let result = sign_in(&cfg, |url| {
        let url = url.to_owned();
        come_back(&url, "code=stolen&state=other");
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            come_back(&url, "code=abc&state={state}");
        });
    })
    .await;
    assert!(result.is_ok());
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn gives_up_after_timeout() {
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let (mut cfg, _) = provider(vec![port]).await;
    cfg.timeout = Duration::from_millis(200);
    assert!(matches!(sign_in(&cfg, |_| {}).await, Err(SignInError::Timeout)));
    TcpListener::bind(("127.0.0.1", port)).await.expect("port is free again");
}

#[tokio::test]
async fn reports_busy_ports() {
    let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = taken.local_addr().unwrap().port();
    let (cfg, _) = provider(vec![port]).await;
    let mut opened = false;
    let result = sign_in(&cfg, |_| opened = true).await;
    assert!(matches!(result, Err(SignInError::PortsBusy(ports)) if ports == [port]));
    assert!(!opened);
}

#[tokio::test]
async fn debug_never_shows_tokens() {
    let (cfg, _) = provider(vec![]).await;
    let tokens = sign_in(&cfg, |url| come_back(url, "code=abc&state={state}")).await.unwrap();
    let text = format!("{tokens:?}");
    assert!(!text.contains("access-123") && !text.contains("refresh-456"), "tokens are visible");
}

#[tokio::test]
async fn an_idle_browser_connection_does_not_block() {
    let (cfg, _) = provider(vec![]).await;
    let result = sign_in(&cfg, |url| {
        let redirect = Url::parse(&query(url)["redirect_uri"]).unwrap();
        let idle = std::net::TcpStream::connect(("127.0.0.1", redirect.port().unwrap())).unwrap();
        std::mem::forget(idle);
        come_back(url, "code=abc&state={state}");
    })
    .await;
    assert!(result.is_ok());
}
